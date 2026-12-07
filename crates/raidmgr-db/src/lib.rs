//! Acceso a SQLite del Raid Manager.
//!
//! - Un pool de lectura y **una** conexión de escritura (SQLite solo admite un escritor).
//! - Migraciones embebidas (`migrations/`), aplicadas al arrancar dentro de una transacción.
//! - Cada escritura: validación de dominio + cambio + fila de auditoría + eventos del outbox,
//!   todo en la misma transacción. Tras el commit se avisa a SSE y al repartidor del outbox.

pub mod audit;
pub mod characters;
pub mod error;
pub mod events;
pub mod external_login;
pub mod guild;
pub mod instances;
pub mod lineup;
pub mod notifications;
pub mod outbox;
pub mod plugins;
pub mod principal;
pub mod rosters;
pub mod sessions;
pub mod signups;
pub mod users;

use std::path::Path;
use std::str::FromStr;
use std::sync::Arc;
use std::time::Duration;

use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Sqlite, SqlitePool, Transaction};
use tokio::sync::{Notify, broadcast};

pub use audit::Actor;
pub use error::{DbError, DbResult};

/// Migraciones embebidas en el binario.
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

/// Instante actual en ms Unix (UTC).
pub fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

/// Algo cambió: las páginas suscritas por SSE deben refrescarse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Change {
    Event(i64),
    Roster(i64),
    /// Avisos, perfil o cuenta de un usuario.
    User(i64),
    /// Una zona entera de la web (lista de usuarios, personajes, plugins…).
    Area(Area),
}

/// Zonas de la web sin un id concreto que vigilar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Area {
    Guild,
    Characters,
    Users,
    Plugins,
    Proposals,
    Instances,
    /// Cualquier escritura auditada.
    Audit,
}

impl Area {
    pub const ALL: [Self; 7] = [
        Self::Guild,
        Self::Characters,
        Self::Users,
        Self::Plugins,
        Self::Proposals,
        Self::Instances,
        Self::Audit,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Guild => "guild",
            Self::Characters => "characters",
            Self::Users => "users",
            Self::Plugins => "plugins",
            Self::Proposals => "proposals",
            Self::Instances => "instances",
            Self::Audit => "audit",
        }
    }

    /// Zona afectada por una fila de auditoría de este tipo de entidad, si la hay.
    pub fn of_entity(kind: &str) -> Option<Self> {
        match kind {
            "guild" | "guild_rank" => Some(Self::Guild),
            "character" => Some(Self::Characters),
            "app_user" => Some(Self::Users),
            "plugin" => Some(Self::Plugins),
            "proposal" => Some(Self::Proposals),
            "instance" => Some(Self::Instances),
            _ => None,
        }
    }
}

impl Change {
    /// Nombre del tema para las suscripciones de la web: `event:7`, `roster:2`, `user:3`, `plugins`…
    pub fn topic(self) -> String {
        match self {
            Self::Event(id) => format!("event:{id}"),
            Self::Roster(id) => format!("roster:{id}"),
            Self::User(id) => format!("user:{id}"),
            Self::Area(a) => a.as_str().to_owned(),
        }
    }
}

/// Cambios acumulados durante una transacción; se publican tras el commit.
#[derive(Debug, Default)]
pub struct Pending {
    changes: Vec<Change>,
    outbox: bool,
}

impl Pending {
    pub fn touch(&mut self, change: Change) {
        if !self.changes.contains(&change) {
            self.changes.push(change);
        }
    }
}

/// Una transacción de escritura con su actor y los avisos pendientes.
pub struct Tx<'a> {
    pub tx: Transaction<'static, Sqlite>,
    pub actor: &'a Actor,
    pub now: i64,
    pub pending: Pending,
}

impl Tx<'_> {
    /// Confirma y publica los cambios.
    pub async fn commit(self, db: &Db) -> DbResult<()> {
        self.tx.commit().await?;
        db.publish(self.pending);
        Ok(())
    }
}

/// Acceso a la base de datos.
#[derive(Clone)]
pub struct Db {
    pub read: SqlitePool,
    write: SqlitePool,
    changes: broadcast::Sender<Change>,
    outbox_wake: Arc<Notify>,
}

impl std::fmt::Debug for Db {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Db").finish_non_exhaustive()
    }
}

impl Db {
    /// Abre (o crea) la base de datos y aplica las migraciones pendientes.
    pub async fn open(path: &Path, read_pool_size: u32) -> DbResult<Self> {
        if let Some(dir) = path.parent()
            && !dir.as_os_str().is_empty()
        {
            std::fs::create_dir_all(dir).map_err(|e| DbError::Io(e.to_string()))?;
        }
        let opts = SqliteConnectOptions::from_str("sqlite://")?
            .filename(path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5))
            .pragma("temp_store", "memory")
            .pragma("cache_size", "-8000");
        let write = SqlitePoolOptions::new()
            .max_connections(1)
            .min_connections(1)
            .connect_with(opts.clone())
            .await?;
        MIGRATOR
            .run(&write)
            .await
            .map_err(|e| DbError::Migrate(e.to_string()))?;
        let read = SqlitePoolOptions::new()
            .max_connections(read_pool_size.max(1))
            .connect_with(opts.read_only(true))
            .await?;
        let (changes, _) = broadcast::channel(256);
        Ok(Self {
            read,
            write,
            changes,
            outbox_wake: Arc::new(Notify::new()),
        })
    }

    /// Empieza una transacción de escritura (`BEGIN IMMEDIATE` en la única conexión de escritura).
    pub async fn begin<'a>(&self, actor: &'a Actor) -> DbResult<Tx<'a>> {
        let tx = self.write.begin_with("BEGIN IMMEDIATE").await?;
        Ok(Tx {
            tx,
            actor,
            now: now_ms(),
            pending: Pending::default(),
        })
    }

    /// Suscripción a los cambios (para SSE).
    pub fn subscribe(&self) -> broadcast::Receiver<Change> {
        self.changes.subscribe()
    }

    /// El repartidor del outbox espera aquí.
    pub fn outbox_wake(&self) -> Arc<Notify> {
        Arc::clone(&self.outbox_wake)
    }

    /// Aviso de un cambio hecho fuera de una [`Tx`] (p. ej. el almacén de un plugin).
    pub fn notify(&self, change: Change) {
        // Sin suscriptores no es un error.
        let _ = self.changes.send(change);
    }

    fn publish(&self, pending: Pending) {
        for c in pending.changes {
            // Sin suscriptores no es un error.
            let _ = self.changes.send(c);
        }
        if pending.outbox {
            self.outbox_wake.notify_one();
        }
    }

    /// Pool de escritura, para tareas de mantenimiento fuera de una transacción de dominio.
    pub fn write_pool(&self) -> &SqlitePool {
        &self.write
    }
}
