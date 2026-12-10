//! Host de pruebas para plugins.
//!
//! Monta el host de verdad (`raidmgr-plugin-host`, con wasmtime y las mismas concesiones y
//! límites) sobre una base de datos SQLite temporal, con una guild ya configurada. Así un plugin
//! se prueba contra el contrato real sin levantar el servidor ni la web.
//!
//! ```ignore
//! let t = TestHost::new("plugins-examples/hola/plugin.toml", "target/.../plugin_hola.wasm").await?;
//! let c = t.character("Ana", "Pérez").await?;
//! let panel = t.render(Slot::CharacterPage, c, "es").await;
//! ```

use std::path::Path;

use raidmgr_db::characters::NewCharacter;
use raidmgr_db::outbox::OutboxEvent;
use raidmgr_db::{Actor, Db, characters, guild, now_ms, plugins};
pub use raidmgr_domain::GrantMode;
use raidmgr_domain::Region;
use raidmgr_plugin_host::manifest::folder_name;
use raidmgr_plugin_host::{CallError, Host, HostConfig, Manifest, PanelView, SecretKey, Slot};

#[derive(Debug, thiserror::Error)]
pub enum TestkitError {
    #[error("E/S: {0}")]
    Io(#[from] std::io::Error),
    #[error("manifiesto: {0}")]
    Manifest(#[from] raidmgr_plugin_host::manifest::ManifestError),
    #[error("host: {0}")]
    Host(#[from] raidmgr_plugin_host::HostError),
    #[error("base de datos: {0}")]
    Db(#[from] raidmgr_db::DbError),
    #[error("el plugin no se cargó (mira los logs)")]
    NotLoaded,
    #[error("secreto: {0}")]
    Secret(String),
}

pub type Result<T> = std::result::Result<T, TestkitError>;

/// Host de pruebas con un único plugin.
pub struct TestHost {
    pub db: Db,
    pub host: Host,
    pub plugin_id: String,
    secret_key: SecretKey,
    _dir: tempfile::TempDir,
}

impl TestHost {
    /// Instala el plugin (manifiesto + `.wasm`), lo activa y concede sus escrituras en modo
    /// **directo** (cámbialo con [`TestHost::grant`] para probar el modo "nada").
    pub async fn new(manifest_path: impl AsRef<Path>, wasm_path: impl AsRef<Path>) -> Result<Self> {
        Self::with_config(manifest_path, wasm_path, HostConfig::default()).await
    }

    pub async fn with_config(
        manifest_path: impl AsRef<Path>,
        wasm_path: impl AsRef<Path>,
        mut cfg: HostConfig,
    ) -> Result<Self> {
        let text = std::fs::read_to_string(manifest_path.as_ref())?;
        let manifest = Manifest::parse(&text)?;
        let dir = tempfile::tempdir()?;
        let pdir = dir
            .path()
            .join("plugins")
            .join(folder_name(&manifest.plugin.id));
        std::fs::create_dir_all(&pdir)?;
        std::fs::write(pdir.join("plugin.toml"), &text)?;
        std::fs::copy(wasm_path.as_ref(), pdir.join(&manifest.plugin.wasm))?;
        // Textos propios del plugin (`locales/<idioma>/*.ftl`), si los trae junto al manifiesto.
        if let Some(src) = manifest_path.as_ref().parent().map(|p| p.join("locales")) {
            for lang in std::fs::read_dir(&src).into_iter().flatten().flatten() {
                let to = pdir.join("locales").join(lang.file_name());
                std::fs::create_dir_all(&to)?;
                for f in std::fs::read_dir(lang.path())?.flatten() {
                    std::fs::copy(f.path(), to.join(f.file_name()))?;
                }
            }
        }
        let db = Db::open(&dir.path().join("test.db"), 2).await?;
        let actor = Actor::system();
        let mut tx = db.begin(&actor).await?;
        guild::save_settings(
            &mut tx,
            guild::SettingsInput {
                region: "eu".into(),
                guild_slug: "test".into(),
                guild_name: "Test".into(),
                ruleset_id: Some(2),
                timezone: "Europe/Madrid".into(),
                default_locale: "es".into(),
            },
        )
        .await?;
        tx.commit(&db).await?;
        cfg.dir = dir.path().join("plugins");
        cfg.cache_dir = None;
        let secret_key = SecretKey::generate();
        let host = Host::load(db.clone(), cfg, Some(secret_key.clone())).await?;
        let plugin_id = manifest.plugin.id.clone();
        if !host.loaded().contains(&plugin_id) {
            return Err(TestkitError::NotLoaded);
        }
        let t = Self {
            db,
            host,
            plugin_id,
            secret_key,
            _dir: dir,
        };
        for cap in &manifest.permissions.write {
            t.grant(&format!("write:{cap}"), GrantMode::Direct).await?;
        }
        t.set_enabled(true).await?;
        Ok(t)
    }

    pub async fn set_enabled(&self, enabled: bool) -> Result<()> {
        let actor = Actor::system();
        let mut tx = self.db.begin(&actor).await?;
        plugins::set_enabled(&mut tx, &self.plugin_id, enabled).await?;
        tx.commit(&self.db).await?;
        self.host.reload(&self.plugin_id).await;
        Ok(())
    }

    /// Concede una capacidad (`read:x` o `write:x`) en un modo, global.
    pub async fn grant(&self, capability: &str, mode: GrantMode) -> Result<()> {
        let actor = Actor::system();
        let mut tx = self.db.begin(&actor).await?;
        plugins::set_grant(&mut tx, &self.plugin_id, capability, None, mode).await?;
        tx.commit(&self.db).await?;
        self.host.reload(&self.plugin_id).await;
        Ok(())
    }

    /// Guarda un secreto del plugin (cifrado, como lo hace la web).
    pub async fn set_secret(&self, name: &str, value: &str) -> Result<()> {
        let (nonce, ct) = self
            .secret_key
            .seal(
                &raidmgr_plugin_host::secrets::aad(&self.plugin_id, name),
                value,
            )
            .map_err(|e| TestkitError::Secret(e.to_string()))?;
        let actor = Actor::system();
        let mut tx = self.db.begin(&actor).await?;
        plugins::set_secret(&mut tx, &self.plugin_id, name, &nonce, &ct).await?;
        tx.commit(&self.db).await?;
        self.host.reload(&self.plugin_id).await;
        Ok(())
    }

    pub async fn set_config(&self, config: &serde_json::Value) -> Result<()> {
        self.set_roster_config(None, true, config).await
    }

    /// Configuración del plugin para un roster (o la global con `None`).
    pub async fn set_roster_config(
        &self,
        roster_id: Option<i64>,
        enabled: bool,
        config: &serde_json::Value,
    ) -> Result<()> {
        let actor = Actor::system();
        let mut tx = self.db.begin(&actor).await?;
        plugins::set_config(&mut tx, &self.plugin_id, roster_id, enabled, config).await?;
        tx.commit(&self.db).await?;
        self.host.reload(&self.plugin_id).await;
        Ok(())
    }

    /// Crea un personaje de la guild y devuelve su id.
    pub async fn character(&self, name: &str, surname: &str) -> Result<i64> {
        let actor = Actor::system();
        let mut tx = self.db.begin(&actor).await?;
        let c = characters::create_manual(
            &mut tx,
            NewCharacter {
                region: Region::Eu,
                name: name.into(),
                surname: surname.into(),
                class_id: Some(1),
                level: Some(60),
                rank_index: None,
            },
        )
        .await?;
        tx.commit(&self.db).await?;
        Ok(c.id)
    }

    pub async fn render(&self, slot: Slot, entity_id: i64, locale: &str) -> Option<PanelView> {
        self.host
            .panels(slot, entity_id, None, locale)
            .await
            .into_iter()
            .find(|p| p.plugin_id == self.plugin_id)
    }

    /// Entrega un evento del core como lo haría el outbox.
    pub async fn event(
        &self,
        kind: &str,
        payload: &serde_json::Value,
    ) -> std::result::Result<(), CallError> {
        let ev = OutboxEvent {
            id: 0,
            uid: format!("test-{}", now_ms()),
            kind: kind.to_owned(),
            payload_json: payload.to_string(),
            origin_plugin_id: None,
            created_at: now_ms(),
        };
        self.host.deliver(&self.plugin_id, &ev).await
    }

    pub async fn action(
        &self,
        action_id: &str,
        payload: Option<&str>,
        viewer: Option<i64>,
    ) -> std::result::Result<(), CallError> {
        self.host
            .action(
                &self.plugin_id,
                action_id,
                payload.map(str::to_owned),
                viewer,
            )
            .await
    }

    pub async fn job(&self, job: &str) -> std::result::Result<(), CallError> {
        self.host.run_job(&self.plugin_id, job).await
    }

    /// Dato propio del plugin colgado de una entidad.
    pub async fn data(&self, kind: &str, entity_id: i64, key: &str) -> Result<Option<String>> {
        Ok(plugins::data_get(
            &self.db.read,
            &self.plugin_id,
            &self.plugin_id,
            kind,
            entity_id,
            key,
        )
        .await?)
    }

    /// Mensajes del log del plugin (más recientes primero).
    pub async fn logs(&self) -> Result<Vec<String>> {
        Ok(plugins::logs(&self.db.read, &self.plugin_id, 200)
            .await?
            .into_iter()
            .map(|l| format!("{} {}", l.level, l.message))
            .collect())
    }

    /// Eventos que el plugin ha emitido (`plugin.<id>.*`).
    pub async fn emitted(&self) -> Result<Vec<String>> {
        Ok(raidmgr_db::outbox::undispatched(&self.db.read, 500)
            .await?
            .into_iter()
            .filter(|e| e.origin_plugin_id.as_deref() == Some(self.plugin_id.as_str()))
            .map(|e| e.kind)
            .collect())
    }
}
