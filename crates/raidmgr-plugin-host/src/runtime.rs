//! Ejecución de plugins con wasmtime (Component Model, WASI 0.2 sin sistema de ficheros, sin
//! entorno ni red directa). Cada plugin tiene una instancia viva protegida por un mutex; si una
//! llamada falla con trap (incluido el tiempo agotado), la instancia se descarta y la siguiente
//! llamada la recrea (y vuelve a llamar a `init`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use raidmgr_db::outbox::OutboxEvent;
use raidmgr_db::{Actor, Area, Change, Db, now_ms, plugins};
use sha2::{Digest, Sha256};
use tracing::{info, warn};
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, Store, StoreLimits, StoreLimitsBuilder};
use wasmtime_wasi::{WasiCtx, WasiCtxView, WasiView};

use crate::manifest::{Manifest, folder_name, parse_every};
use crate::marketplace::MarketError;
use crate::secrets::SecretKey;
use crate::view::PanelView;
use crate::{CallError, HookResponse};

wasmtime::component::bindgen!({
    path: "../../wit",
    world: "plugin",
});

pub(crate) use raidmgr::plugin::types as wit;
pub(crate) use raidmgr::plugin::ui as wui;

/// Milisegundos por tic de epoch (resolución de los límites de tiempo).
const TICK_MS: u64 = 10;

/// Límites y rutas del host (sección `[plugins]` de la configuración).
#[derive(Debug, Clone)]
pub struct HostConfig {
    /// URL pública de la web (sin `/` final); los hooks la reciben en `x-raidmgr-hook-base`.
    pub public_url: String,
    pub dir: PathBuf,
    pub cache_dir: Option<PathBuf>,
    pub interactive_timeout: Duration,
    pub job_timeout: Duration,
    pub memory_limit_bytes: usize,
    pub max_http_response_bytes: usize,
    pub max_consecutive_failures: i64,
    /// Copias locales de los marketplaces (`<dir>/<id>`).
    pub marketplace_dir: PathBuf,
    /// Tiempo máximo de un `git clone` de un marketplace.
    pub git_timeout: Duration,
    /// Acepta marketplaces `file://` (solo tests).
    pub allow_local_marketplaces: bool,
}

impl Default for HostConfig {
    fn default() -> Self {
        Self {
            public_url: "http://localhost:8080".into(),
            dir: "plugins".into(),
            cache_dir: None,
            interactive_timeout: Duration::from_secs(2),
            job_timeout: Duration::from_secs(30),
            memory_limit_bytes: 64 << 20,
            max_http_response_bytes: 10 << 20,
            max_consecutive_failures: 5,
            marketplace_dir: "data/marketplaces".into(),
            git_timeout: Duration::from_secs(60),
            allow_local_marketplaces: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum HostError {
    #[error("wasmtime: {0}")]
    Wasm(String),
    #[error("base de datos: {0}")]
    Db(#[from] raidmgr_db::DbError),
    #[error("E/S: {0}")]
    Io(#[from] std::io::Error),
}

/// Lo que comparten todas las instancias.
pub(crate) struct Shared {
    pub engine: Engine,
    pub linker: Linker<State>,
    pub db: Db,
    pub cfg: HostConfig,
    pub secret_key: Option<SecretKey>,
    pub http: reqwest::Client,
    pub rt: tokio::runtime::Handle,
    pub plugins: RwLock<BTreeMap<String, Arc<Loaded>>>,
    stop: Arc<AtomicBool>,
}

impl Drop for Shared {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

pub(crate) struct Loaded {
    pub id: String,
    pub manifest: Arc<Manifest>,
    pub component: Component,
    pub enabled: AtomicBool,
    /// Puede completar un login externo ya (ver `Host::identity_providers`).
    pub login_ready: AtomicBool,
    pub instance: Mutex<Option<Live>>,
    /// Segunda instancia solo para pintar paneles: una página nunca espera a que acabe una
    /// tarea larga del plugin (sincronizar, imágenes). El estado del plugin vive en la base de
    /// datos (kv, datos), así que las dos ven lo mismo.
    pub render: Mutex<Option<Live>>,
    pub texts: crate::texts::Texts,
    /// Último panel pintado por hueco, entidad, usuario e idioma: se enseña mientras el plugin
    /// está ocupado (p. ej. sincronizando), para que la página no espere ni se quede sin él.
    pub last_panels: Mutex<std::collections::HashMap<PanelKey, (Instant, crate::PanelView)>>,
}

pub(crate) type PanelKey = (&'static str, i64, Option<i64>, String);

pub(crate) struct Live {
    store: Store<State>,
    bindings: Plugin,
}

/// Estado de cada `Store`: identidad del plugin y acceso al core.
pub(crate) struct State {
    pub id: String,
    pub manifest: Arc<Manifest>,
    pub shared: std::sync::Weak<Shared>,
    pub depth: u32,
    /// La llamada en curso escribió en su almacén o en sus datos: hay que avisar a la web.
    pub wrote: bool,
    wasi: WasiCtx,
    table: ResourceTable,
    limits: StoreLimits,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

fn wasm_err(e: impl std::fmt::Display) -> HostError {
    HostError::Wasm(e.to_string())
}

impl Shared {
    pub fn new(
        db: Db,
        cfg: HostConfig,
        secret_key: Option<SecretKey>,
        rt: tokio::runtime::Handle,
    ) -> Result<Arc<Self>, HostError> {
        let mut wc = Config::new();
        wc.wasm_component_model(true).epoch_interruption(true);
        if let Some(dir) = &cfg.cache_dir {
            std::fs::create_dir_all(dir)?;
            // wasmtime exige una ruta absoluta; la de config.toml suele ser relativa.
            let dir = std::fs::canonicalize(dir)?;
            let mut cc = wasmtime::CacheConfig::new();
            cc.with_directory(dir);
            wc.cache(Some(wasmtime::Cache::new(cc).map_err(wasm_err)?));
        }
        let engine = Engine::new(&wc).map_err(wasm_err)?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_sync(&mut linker).map_err(wasm_err)?;
        Plugin::add_to_linker::<_, HasSelf<State>>(&mut linker, |s| s).map_err(wasm_err)?;
        // Sin redirecciones: una respuesta 3xx no puede sacar al plugin de su lista de dominios.
        let http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("raidmgr-plugin-host/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(wasm_err)?;
        let stop = Arc::new(AtomicBool::new(false));
        {
            let (engine, stop) = (engine.clone(), stop.clone());
            std::thread::Builder::new()
                .name("wasm-epoch".into())
                .spawn(move || {
                    while !stop.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(TICK_MS));
                        engine.increment_epoch();
                    }
                })?;
        }
        Ok(Arc::new(Self {
            engine,
            linker,
            db,
            cfg,
            secret_key,
            http,
            rt,
            plugins: RwLock::new(BTreeMap::new()),
            stop,
        }))
    }

    pub fn get(&self, id: &str) -> Option<Arc<Loaded>> {
        self.plugins.read().ok()?.get(id).cloned()
    }

    pub fn all(&self) -> Vec<Arc<Loaded>> {
        self.plugins
            .read()
            .map_or_else(|_| Vec::new(), |m| m.values().cloned().collect())
    }

    /// Busca plugins en `dir`, los registra en la BD y los compila. Un plugin roto se salta.
    pub async fn scan(self: &Arc<Self>) -> Result<(), HostError> {
        let dir = self.cfg.dir.clone();
        if !dir.exists() {
            info!(dir = %dir.display(), "sin carpeta de plugins");
            return Ok(());
        }
        // Las carpetas que empiezan por "." son temporales de una instalación (marketplace).
        let mut entries: Vec<PathBuf> = std::fs::read_dir(&dir)?
            .flatten()
            .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        entries.sort();
        for path in entries {
            match self.load_one(&path).await {
                Ok(id) => info!(plugin = %id, "plugin cargado"),
                Err(e) => warn!(dir = %path.display(), error = %e, "plugin no cargado"),
            }
        }
        Ok(())
    }

    /// Instala (o actualiza) en `plugins/` la carpeta `src` de un catálogo y la carga sin
    /// reiniciar. Antes de tocar la instalada comprueba que el componente compila y encaja.
    pub async fn install(
        self: &Arc<Self>,
        src: &Path,
        folder: &str,
    ) -> Result<String, MarketError> {
        let entry = crate::marketplace::read_entry(src, folder)?;
        let dir = self.cfg.dir.clone();
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join(format!(".install-{folder}"));
        let old = dir.join(format!(".old-{folder}"));
        let target = dir.join(folder);
        for d in [&tmp, &old] {
            if d.exists() {
                std::fs::remove_dir_all(d)?;
            }
        }
        crate::marketplace::copy_plugin(src, &tmp)?;
        let bytes = std::fs::read(tmp.join(&entry.manifest.plugin.wasm))?;
        let engine = self.engine.clone();
        let checked = tokio::task::spawn_blocking(move || Component::new(&engine, &bytes))
            .await
            .map_err(|e| MarketError::BadPlugin(e.to_string()))
            .and_then(|r| r.map_err(|e| MarketError::BadPlugin(e.to_string())))
            .and_then(|c| {
                self.linker
                    .instantiate_pre(&c)
                    .map(|_| ())
                    .map_err(|e| MarketError::BadPlugin(e.to_string()))
            });
        if let Err(e) = checked {
            std::fs::remove_dir_all(&tmp)?;
            return Err(e);
        }
        if target.exists() {
            std::fs::rename(&target, &old)?;
        }
        std::fs::rename(&tmp, &target)?;
        if old.exists() {
            std::fs::remove_dir_all(&old)?;
        }
        self.load_one(&target)
            .await
            .map_err(|e| MarketError::BadPlugin(e.to_string()))
    }

    async fn load_one(self: &Arc<Self>, path: &Path) -> Result<String, HostError> {
        let text = std::fs::read_to_string(path.join("plugin.toml"))?;
        let manifest = Manifest::parse(&text).map_err(wasm_err)?;
        let id = manifest.plugin.id.clone();
        let folder = path
            .file_name()
            .and_then(|f| f.to_str())
            .unwrap_or_default();
        if folder != folder_name(&id) {
            return Err(HostError::Wasm(format!(
                "la carpeta debe llamarse {}",
                folder_name(&id)
            )));
        }
        let bytes = std::fs::read(path.join(&manifest.plugin.wasm))?;
        let sha = hex::encode(Sha256::digest(&bytes));
        let engine = self.engine.clone();
        let component = tokio::task::spawn_blocking(move || Component::new(&engine, &bytes))
            .await
            .map_err(wasm_err)?
            .map_err(wasm_err)?;
        // Comprobación temprana: que el componente encaje con el contrato.
        self.linker.instantiate_pre(&component).map_err(wasm_err)?;

        let manifest_json = serde_json::to_value(&manifest).map_err(wasm_err)?;
        let actor = Actor::system();
        let mut tx = self.db.begin(&actor).await?;
        let reg = plugins::register(
            &mut tx,
            &id,
            &manifest.plugin.version,
            &manifest.plugin.api,
            &sha,
            &manifest_json,
            &manifest.permissions.read,
            &manifest.permissions.write,
        )
        .await?;
        tx.commit(&self.db).await?;
        let now = now_ms();
        for s in &manifest.schedule {
            if let Some(every) = parse_every(&s.every) {
                plugins::ensure_job(self.db.write_pool(), &id, &s.job, now + every).await?;
            }
        }
        let enabled = plugins::get(&self.db.read, &id)
            .await?
            .is_some_and(|p| p.enabled);
        info!(plugin = %id, registered = ?reg, enabled, "plugin registrado");
        // Textos propios (D-75): solo una subcarpeta del plugin, nunca fuera de ella.
        let texts_dir = manifest
            .i18n
            .as_ref()
            .and_then(|v| v.get("dir"))
            .and_then(toml::Value::as_str)
            .unwrap_or("locales");
        let texts = if Path::new(texts_dir)
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)))
        {
            crate::texts::Texts::load(&id, &path.join(texts_dir))
        } else {
            crate::texts::Texts::default()
        };
        let loaded = Arc::new(Loaded {
            id: id.clone(),
            manifest: Arc::new(manifest),
            component,
            enabled: AtomicBool::new(enabled),
            login_ready: AtomicBool::new(false),
            instance: Mutex::new(None),
            render: Mutex::new(None),
            texts,
            last_panels: Mutex::new(std::collections::HashMap::new()),
        });
        loaded
            .login_ready
            .store(login_ready(&self.db, &loaded).await, Ordering::Relaxed);
        if let Ok(mut m) = self.plugins.write() {
            m.insert(id.clone(), loaded);
        }
        Ok(id)
    }

    /// Ejecuta `f` sobre la instancia viva del plugin (creándola si hace falta), con límite de tiempo.
    pub fn call<R>(
        self: &Arc<Self>,
        id: &str,
        timeout: Duration,
        depth: u32,
        f: impl FnOnce(&mut Store<State>, &Plugin) -> wasmtime::Result<Result<R, wit::PluginError>>,
    ) -> Result<R, CallError> {
        self.call_with(id, timeout, timeout, depth, true, f)
    }

    /// Pinta un panel con la instancia de pintar ([`Loaded::render`]). No avisa a la web.
    pub fn call_render<R>(
        self: &Arc<Self>,
        id: &str,
        timeout: Duration,
        lock_wait: Duration,
        f: impl FnOnce(&mut Store<State>, &Plugin) -> wasmtime::Result<Result<R, wit::PluginError>>,
    ) -> Result<R, CallError> {
        let loaded = self.get(id).ok_or(CallError::Unavailable)?;
        self.run_on(&loaded, &loaded.render, (timeout, lock_wait), 0, false, f)
    }

    /// Como [`Self::call`]; con `notify = false` no avisa a la web aunque el plugin escriba
    /// (pintar un panel no debe provocar otro repintado).
    /// `lock_wait` es cuánto se espera si el plugin está ocupado con otra llamada; pasado ese
    /// tiempo devuelve [`CallError::Busy`], que no cuenta como fallo.
    pub fn call_with<R>(
        self: &Arc<Self>,
        id: &str,
        timeout: Duration,
        lock_wait: Duration,
        depth: u32,
        notify: bool,
        f: impl FnOnce(&mut Store<State>, &Plugin) -> wasmtime::Result<Result<R, wit::PluginError>>,
    ) -> Result<R, CallError> {
        let loaded = self.get(id).ok_or(CallError::Unavailable)?;
        self.run_on(
            &loaded,
            &loaded.instance,
            (timeout, lock_wait),
            depth,
            notify,
            f,
        )
    }

    /// `limits`: (tiempo máximo de la llamada, espera si la instancia está ocupada).
    fn run_on<R>(
        self: &Arc<Self>,
        loaded: &Loaded,
        slot: &Mutex<Option<Live>>,
        (timeout, lock_wait): (Duration, Duration),
        depth: u32,
        notify: bool,
        f: impl FnOnce(&mut Store<State>, &Plugin) -> wasmtime::Result<Result<R, wit::PluginError>>,
    ) -> Result<R, CallError> {
        if !loaded.enabled.load(Ordering::Relaxed) {
            return Err(CallError::Unavailable);
        }
        // try_lock con espera acotada: evita bloqueos mutuos en llamadas entre plugins.
        let start = Instant::now();
        let mut guard = loop {
            match slot.try_lock() {
                Ok(g) => break g,
                Err(std::sync::TryLockError::Poisoned(p)) => break p.into_inner(),
                Err(std::sync::TryLockError::WouldBlock) => {
                    if start.elapsed() > lock_wait {
                        return Err(CallError::Busy);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        };
        if guard.is_none() {
            *guard = Some(self.instantiate(loaded, depth)?);
        }
        let Some(live) = guard.as_mut() else {
            return Err(CallError::Unavailable);
        };
        live.store.data_mut().depth = depth;
        live.store.data_mut().wrote = false;
        live.store.set_epoch_deadline(ticks(timeout));
        let res = f(&mut live.store, &live.bindings);
        if std::mem::take(&mut live.store.data_mut().wrote) && notify {
            self.db.notify(Change::Area(Area::Plugins));
        }
        match res {
            Ok(Ok(r)) => Ok(r),
            Ok(Err(e)) => Err(CallError::Failed(describe(&e))),
            Err(trap) => {
                *guard = None;
                Err(CallError::Failed(format!("trap: {trap:#}")))
            }
        }
    }

    fn instantiate(self: &Arc<Self>, loaded: &Loaded, depth: u32) -> Result<Live, CallError> {
        let state = State {
            id: loaded.id.clone(),
            manifest: loaded.manifest.clone(),
            shared: Arc::downgrade(self),
            depth,
            wrote: false,
            wasi: WasiCtx::builder().build(),
            table: ResourceTable::new(),
            limits: StoreLimitsBuilder::new()
                .memory_size(self.cfg.memory_limit_bytes)
                .instances(4)
                .build(),
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_epoch_deadline(ticks(self.cfg.interactive_timeout));
        let bindings = Plugin::instantiate(&mut store, &loaded.component, &self.linker)
            .map_err(|e| CallError::Failed(format!("instanciar: {e:#}")))?;
        let config = self.rt.block_on(global_config(&self.db, &loaded.id));
        match bindings
            .raidmgr_plugin_handler()
            .call_init(&mut store, &config)
        {
            Ok(Ok(())) => Ok(Live { store, bindings }),
            Ok(Err(e)) => Err(CallError::Failed(format!("init: {}", describe(&e)))),
            Err(trap) => Err(CallError::Failed(format!("init: {trap:#}"))),
        }
    }

    /// Fallo de un plugin: cuenta para la desactivación automática.
    pub async fn record_failure(&self, id: &str, msg: &str) {
        let actor = Actor::system();
        let res = async {
            let mut tx = self.db.begin(&actor).await?;
            let disabled =
                plugins::record_failure(&mut tx, id, self.cfg.max_consecutive_failures, msg)
                    .await?;
            tx.commit(&self.db).await?;
            Ok::<_, raidmgr_db::DbError>(disabled)
        }
        .await;
        match res {
            Ok(true) => {
                if let Some(p) = self.get(id) {
                    p.enabled.store(false, Ordering::Relaxed);
                }
                warn!(plugin = %id, "plugin desactivado por fallos seguidos");
            }
            Ok(false) => {}
            Err(e) => warn!(plugin = %id, error = %e, "no se pudo registrar el fallo"),
        }
        let _ = plugins::log(self.db.write_pool(), id, "error", msg, now_ms()).await;
    }
}

fn ticks(d: Duration) -> u64 {
    (d.as_millis() as u64 / TICK_MS).max(1)
}

pub(crate) fn describe(e: &wit::PluginError) -> String {
    match e {
        wit::PluginError::NotFound => "not-found".into(),
        wit::PluginError::PermissionDenied(m) => format!("permission-denied: {m}"),
        wit::PluginError::Invalid(m) => format!("invalid: {m}"),
        wit::PluginError::RateLimited => "rate-limited".into(),
        wit::PluginError::Timeout => "timeout".into(),
        wit::PluginError::Internal(m) => format!("internal: {m}"),
    }
}

/// Configuración efectiva para un roster: la global con la del roster encima (claves de primer
/// nivel). Si alguna no es un objeto JSON, gana la del roster tal cual.
pub(crate) fn merge_config(global: &str, roster: Option<&str>) -> String {
    let Some(roster) = roster else {
        return global.to_owned();
    };
    match (
        serde_json::from_str::<serde_json::Value>(global),
        serde_json::from_str::<serde_json::Value>(roster),
    ) {
        (Ok(serde_json::Value::Object(mut g)), Ok(serde_json::Value::Object(r))) => {
            g.extend(r);
            serde_json::Value::Object(g).to_string()
        }
        _ => roster.to_owned(),
    }
}

/// `(activo en ese roster, configuración efectiva)`. Sin configuración propia, el roster usa
/// la global y el plugin está activo en él.
pub(crate) async fn roster_config(db: &Db, id: &str, roster_id: Option<i64>) -> (bool, String) {
    let rows = plugins::configs(&db.read, id).await.unwrap_or_default();
    let global = rows
        .iter()
        .find(|c| c.roster_id.is_none())
        .map_or_else(|| "{}".to_owned(), |c| c.config_json.clone());
    let own = roster_id.and_then(|r| rows.iter().find(|c| c.roster_id == Some(r)));
    (
        own.is_none_or(|c| c.enabled),
        merge_config(&global, own.map(|c| c.config_json.as_str())),
    )
}

async fn global_config(db: &Db, id: &str) -> String {
    plugins::configs(&db.read, id)
        .await
        .ok()
        .and_then(|c| {
            c.into_iter()
                .find(|c| c.roster_id.is_none())
                .map(|c| c.config_json)
        })
        .unwrap_or_else(|| "{}".to_owned())
}

// ---------------------------------------------------------------------------
// Llamadas a exports, ya con tipos del core
// ---------------------------------------------------------------------------

pub(crate) fn core_event(e: &OutboxEvent) -> wit::CoreEvent {
    wit::CoreEvent {
        uid: e.uid.clone(),
        kind: e.kind.clone(),
        occurred_at_ms: e.created_at,
        payload_json: e.payload_json.clone(),
        origin_plugin: e.origin_plugin_id.clone(),
    }
}

pub(crate) fn wit_slot(slot: crate::Slot) -> wui::Slot {
    match slot {
        crate::Slot::GuildPage => wui::Slot::GuildPage,
        crate::Slot::CharacterPage => wui::Slot::CharacterPage,
        crate::Slot::RosterPage => wui::Slot::RosterPage,
        crate::Slot::EventPage => wui::Slot::EventPage,
        crate::Slot::LineupRow => wui::Slot::LineupRow,
        crate::Slot::PluginAdmin => wui::Slot::PluginAdmin,
        crate::Slot::GuildActions => wui::Slot::GuildActions,
    }
}

pub(crate) fn panel_view(plugin_id: &str, p: wui::Panel) -> PanelView {
    use crate::view::{BadgeLevel, ButtonState, Component as C, safe_link};
    let level = |l: wui::BadgeLevel| match l {
        wui::BadgeLevel::Info => BadgeLevel::Info,
        wui::BadgeLevel::Ok => BadgeLevel::Ok,
        wui::BadgeLevel::Warn => BadgeLevel::Warn,
        wui::BadgeLevel::Danger => BadgeLevel::Danger,
    };
    let components = p
        .components
        .into_iter()
        .take(100)
        .filter_map(|c| {
            Some(match c {
                wui::Component::Heading(t) => C::Heading(t),
                wui::Component::Text(t) => C::Text(t),
                wui::Component::Pairs(kv) => {
                    C::Pairs(kv.into_iter().map(|k| (k.key, k.value)).collect())
                }
                wui::Component::Badge(b) => C::Badge {
                    label: b.label,
                    level: level(b.level),
                },
                wui::Component::Table(t) => C::Table {
                    columns: t.columns,
                    rows: t.rows.into_iter().take(200).collect(),
                },
                // Enlaces que no son http(s) se descartan.
                wui::Component::Link(l) => {
                    if !safe_link(&l.url) {
                        return None;
                    }
                    C::Link {
                        label: l.label,
                        url: l.url,
                    }
                }
                wui::Component::Button(b) => C::Button {
                    label: b.label,
                    action_id: b.action_id,
                    payload_json: b.payload_json,
                    confirm: b.confirm,
                    state: match b.state {
                        wui::ButtonState::Ready => ButtonState::Ready,
                        wui::ButtonState::Busy => ButtonState::Busy,
                        // Tope: un día (un plugin no puede bloquear un botón para siempre).
                        wui::ButtonState::Wait(s) => ButtonState::Wait(s.min(86_400)),
                    },
                },
            })
        })
        .collect();
    PanelView {
        plugin_id: plugin_id.to_owned(),
        title: p.title,
        components,
    }
}

pub(crate) fn hook_response(r: wit::HttpResponse) -> HookResponse {
    HookResponse {
        status: r.status,
        headers: r.headers.into_iter().map(|h| (h.name, h.value)).collect(),
        body: r.body,
    }
}

/// ¿Puede completar un login externo? Proveedor de identidad, `write:identity` en directo y
/// todos sus secretos puestos (D-104).
pub(crate) async fn login_ready(db: &Db, p: &Loaded) -> bool {
    if !p.manifest.is_identity_provider() {
        return false;
    }
    let mode = plugins::effective_mode(&db.read, &p.id, "write:identity", None)
        .await
        .ok()
        .flatten();
    if mode != Some(raidmgr_domain::GrantMode::Direct) {
        return false;
    }
    let set = plugins::secret_names(&db.read, &p.id)
        .await
        .unwrap_or_default();
    p.manifest.secrets.names.iter().all(|n| set.contains(n))
}

#[cfg(test)]
mod config_tests {
    use super::merge_config;

    #[test]
    fn roster_keys_override_the_global_ones() {
        assert_eq!(
            merge_config(r#"{"a":1,"b":2}"#, Some(r#"{"b":3,"c":4}"#)),
            r#"{"a":1,"b":3,"c":4}"#
        );
        assert_eq!(merge_config(r#"{"a":1}"#, None), r#"{"a":1}"#);
        assert_eq!(merge_config("[1]", Some(r#"{"b":1}"#)), r#"{"b":1}"#);
    }
}
