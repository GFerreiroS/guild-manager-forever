//! Host de plugins: carga los componentes WASM de `plugins/`, aplica concesiones y límites,
//! implementa el contrato (`wit/raidmgr-plugin.wit`) y pinta sus paneles declarativos.

mod imports;
pub mod manifest;
pub mod marketplace;
mod runtime;
pub mod secrets;
mod texts;
pub mod view;
pub mod write;

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use raidmgr_db::Db;
use raidmgr_db::outbox::OutboxEvent;
use tracing::warn;

pub use manifest::{API_VERSION, Manifest};
pub use marketplace::{Catalog, Entry as CatalogEntry, MarketError};
pub use runtime::{HostConfig, HostError};
pub use secrets::{SecretError, SecretKey};
pub use view::{BadgeLevel, ButtonState, Component, PanelView, Slot, safe_link};
pub use write::{WriteOp, WriteOutcome, submit};

use crate::runtime::{Shared, core_event, hook_response, panel_view, wit, wit_slot, wui};

/// Cuánto espera un panel si la instancia de pintar está ocupada (otro panel, que tarda
/// milisegundos) antes de enseñar el último que pintó.
const PANEL_LOCK_WAIT: Duration = Duration::from_millis(500);
/// Tope de paneles guardados por plugin (al llegar se vacía; es solo un respaldo).
const PANEL_CACHE_MAX: usize = 2_000;

/// Cabecera con la URL pública del hook del plugin (la pone el host; nunca viene de fuera).
pub const HOOK_BASE_HEADER: &str = "x-raidmgr-hook-base";

/// Error de una llamada a un plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CallError {
    /// El plugin no está cargado o está desactivado.
    Unavailable,
    /// El plugin devolvió un error o superó sus límites.
    Failed(String),
    /// El plugin está ocupado con otra llamada (p. ej. una tarea larga). No es un fallo: se
    /// reintenta más tarde.
    Busy,
}

/// Correo que el core pide enviar a un plugin con `write:email`.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Email {
    pub to: String,
    pub subject: String,
    pub text: String,
    pub html: String,
}

/// Respuesta de un webhook (`on-http`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Host de plugins. `Host::default()` es un host sin plugins (tests, o sin carpeta `plugins/`).
#[derive(Default)]
pub struct Host {
    shared: Option<Arc<Shared>>,
    /// Una operación de marketplace (descargar, instalar) a la vez.
    market: tokio::sync::Mutex<()>,
}

impl std::fmt::Debug for Host {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.shared.as_ref().map_or(0, |s| s.all().len());
        f.debug_struct("Host")
            .field("plugins", &n)
            .field("market", &self.market)
            .finish()
    }
}

impl Host {
    /// Crea el motor, busca los plugins de `cfg.dir`, los registra y los compila.
    pub async fn load(
        db: Db,
        cfg: HostConfig,
        secret_key: Option<SecretKey>,
    ) -> Result<Self, HostError> {
        let shared = Shared::new(db, cfg, secret_key, tokio::runtime::Handle::current())?;
        shared.scan().await?;
        Ok(Self {
            shared: Some(shared),
            market: tokio::sync::Mutex::new(()),
        })
    }

    /// Plugins que ofrecen login con una cuenta externa y pueden completarlo ya: `(id, nombre)`.
    /// Activos, con `write:identity` en modo directo y con todos sus secretos puestos; si no,
    /// el botón «Entrar con …» no sale (llevaría a un error). Se recalcula al cargar el plugin y
    /// en cada [`Host::reload`] (cambios de concesiones, secretos o activación).
    pub fn identity_providers(&self) -> Vec<(String, String)> {
        self.shared.as_ref().map_or_else(Vec::new, |s| {
            s.all()
                .into_iter()
                .filter(|p| {
                    p.enabled.load(Ordering::Relaxed) && p.login_ready.load(Ordering::Relaxed)
                })
                .map(|p| (p.id.clone(), p.manifest.plugin.name.clone()))
                .collect()
        })
    }

    /// ¿Hay un plugin activo que pueda enviar correos? (no mira la concesión; ver
    /// [`Host::send_email`]).
    pub fn email_provider(&self) -> Option<String> {
        self.shared.as_ref().and_then(|s| {
            s.all()
                .into_iter()
                .find(|p| p.enabled.load(Ordering::Relaxed) && p.manifest.is_email_provider())
                .map(|p| p.id.clone())
        })
    }

    /// Envía un correo con el primer plugin activo que tenga `write:email` concedido en modo
    /// directo. Puede tardar (llama a un servicio externo): no lo esperes desde una página.
    pub async fn send_email(&self, email: &Email) -> Result<String, CallError> {
        let Some(sh) = self.shared.clone() else {
            return Err(CallError::Unavailable);
        };
        let mut chosen = None;
        for p in sh.all() {
            if !p.enabled.load(Ordering::Relaxed) || !p.manifest.is_email_provider() {
                continue;
            }
            let mode = raidmgr_db::plugins::effective_mode(&sh.db.read, &p.id, "write:email", None)
                .await
                .ok()
                .flatten();
            if mode == Some(raidmgr_domain::GrantMode::Direct) {
                chosen = Some(p.id.clone());
                break;
            }
        }
        let Some(id) = chosen else {
            return Err(CallError::Unavailable);
        };
        let args = serde_json::to_string(email).map_err(|e| CallError::Failed(e.to_string()))?;
        let pid = id.clone();
        self.blocking(&id, Timeout::Job, move |sh, t| {
            sh.call(&pid, t, 0, |store, b| {
                b.raidmgr_plugin_handler()
                    .call_call(store, manifest::EMAIL_FUNCTION, &args)
            })
        })
        .await?;
        Ok(id)
    }

    /// Copia local del marketplace `id`.
    fn marketplace_repo(&self, id: i64) -> Option<std::path::PathBuf> {
        self.shared
            .as_ref()
            .map(|s| s.cfg.marketplace_dir.join(id.to_string()))
    }

    /// Descarga (o vuelve a descargar) el marketplace `id` desde `url` y lee su catálogo.
    /// Es lo único del core que habla con git, y solo cuando lo pide el GM (D-101).
    pub async fn fetch_marketplace(&self, id: i64, url: &str) -> Result<Catalog, MarketError> {
        let (Some(sh), Some(repo)) = (&self.shared, self.marketplace_repo(id)) else {
            return Err(MarketError::NotInCatalog);
        };
        let _one = self.market.lock().await;
        marketplace::fetch(
            url,
            &repo,
            sh.cfg.git_timeout,
            sh.cfg.allow_local_marketplaces,
        )
        .await?;
        Ok(marketplace::read_catalog(&repo)?.unwrap_or_default())
    }

    /// ¿Acepta esta URL como marketplace?
    pub fn marketplace_url_ok(&self, url: &str) -> bool {
        let local = self
            .shared
            .as_ref()
            .is_some_and(|s| s.cfg.allow_local_marketplaces);
        marketplace::validate_url(url, local).is_ok()
    }

    /// Catálogo ya descargado del marketplace `id` (`None` si nunca se descargó).
    pub fn catalog(&self, id: i64) -> Result<Option<Catalog>, MarketError> {
        match self.marketplace_repo(id) {
            Some(repo) => marketplace::read_catalog(&repo),
            None => Ok(None),
        }
    }

    /// Borra la copia local de un marketplace que se quita.
    pub fn forget_marketplace(&self, id: i64) -> Result<(), MarketError> {
        if let Some(repo) = self.marketplace_repo(id)
            && repo.exists()
        {
            std::fs::remove_dir_all(repo)?;
        }
        Ok(())
    }

    /// Instala o actualiza el plugin `folder` del marketplace `id` y lo carga sin reiniciar.
    /// Queda como estaba (activo o no); un plugin nuevo empieza desactivado y sin escrituras, y
    /// los permisos nuevos de una actualización empiezan denegados.
    pub async fn install(&self, market_id: i64, folder: &str) -> Result<String, MarketError> {
        let (Some(sh), Some(repo)) = (&self.shared, self.marketplace_repo(market_id)) else {
            return Err(MarketError::NotInCatalog);
        };
        let _one = self.market.lock().await;
        let known = marketplace::read_catalog(&repo)?
            .is_some_and(|c| c.entries.iter().any(|e| e.folder == folder));
        if !known {
            return Err(MarketError::NotInCatalog);
        }
        let id = sh.install(&repo.join("dist").join(folder), folder).await?;
        self.reload(&id).await;
        Ok(id)
    }

    /// Descarga el plugin (deja de recibir llamadas; las que estén en marcha terminan) y borra
    /// su carpeta de `plugins/`. Lo de la base de datos lo hace `raidmgr_db::plugins::uninstall`.
    pub async fn uninstall(&self, plugin_id: &str) -> Result<(), MarketError> {
        let Some(sh) = &self.shared else {
            return Ok(());
        };
        let _one = self.market.lock().await;
        if let Ok(mut m) = sh.plugins.write() {
            m.remove(plugin_id);
        }
        let dir = sh.cfg.dir.join(manifest::folder_name(plugin_id));
        // El id viene de la BD, pero se comprueba igual que sea una sola carpeta.
        let one_folder = std::path::Path::new(&manifest::folder_name(plugin_id))
            .components()
            .count()
            == 1;
        if one_folder && dir.is_dir() {
            std::fs::remove_dir_all(dir)?;
        }
        Ok(())
    }

    /// IDs de los plugins cargados.
    pub fn loaded(&self) -> Vec<String> {
        self.shared.as_ref().map_or_else(Vec::new, |s| {
            s.all().into_iter().map(|p| p.id.clone()).collect()
        })
    }

    async fn blocking<R: Send + 'static>(
        &self,
        id: &str,
        timeout_kind: Timeout,
        f: impl FnOnce(&Arc<Shared>, Duration) -> Result<R, CallError> + Send + 'static,
    ) -> Result<R, CallError> {
        let Some(sh) = self.shared.clone() else {
            return Err(CallError::Unavailable);
        };
        let timeout = match timeout_kind {
            Timeout::Interactive => sh.cfg.interactive_timeout,
            Timeout::Job => sh.cfg.job_timeout,
        };
        let sh2 = sh.clone();
        let res = tokio::task::spawn_blocking(move || f(&sh2, timeout))
            .await
            .unwrap_or_else(|e| Err(CallError::Failed(format!("tarea: {e}"))));
        if let Err(CallError::Failed(msg)) = &res {
            warn!(plugin = %id, error = %msg, "llamada a plugin fallida");
            if matches!(timeout_kind, Timeout::Interactive) {
                sh.record_failure(id, msg).await;
            }
        }
        res
    }

    /// Paneles de los plugins activos para un hueco de la web.
    pub async fn panels(
        &self,
        slot: Slot,
        entity_id: i64,
        viewer: Option<i64>,
        locale: &str,
    ) -> Vec<PanelView> {
        self.panels_for(slot, entity_id, viewer, locale, &|_| true)
            .await
    }

    /// Como [`Host::panels`], solo con los plugins que `allow` deja ver a quien mira (D-94).
    /// Los demás ni se llaman.
    pub async fn panels_for(
        &self,
        slot: Slot,
        entity_id: i64,
        viewer: Option<i64>,
        locale: &str,
        allow: &(dyn Fn(&str) -> bool + Sync),
    ) -> Vec<PanelView> {
        let Some(sh) = &self.shared else {
            return Vec::new();
        };
        // Roster de la página: un plugin desactivado en ese roster no pinta nada en él.
        let roster = match slot {
            Slot::RosterPage => Some(entity_id),
            Slot::EventPage => raidmgr_db::events::get(&sh.db.read, entity_id)
                .await
                .ok()
                .flatten()
                .map(|e| e.roster_id),
            _ => None,
        };
        let mut out = Vec::new();
        for p in sh.all() {
            if !p.enabled.load(Ordering::Relaxed)
                || !p.manifest.has_slot(slot.as_str())
                || !allow(&p.id)
            {
                continue;
            }
            if roster.is_some() && !runtime::roster_config(&sh.db, &p.id, roster).await.0 {
                continue;
            }
            let ctx = wui::RenderContext {
                slot: wit_slot(slot),
                entity_id,
                viewer_user_id: viewer,
                locale: locale.to_owned(),
            };
            let id = p.id.clone();
            let res = self
                .blocking(&p.id, Timeout::Interactive, move |sh, t| {
                    // Si está ocupado no se espera: se enseña el último panel (abajo).
                    sh.call_render(&id, t, PANEL_LOCK_WAIT, |store, b| {
                        b.raidmgr_plugin_handler().call_render_panel(store, &ctx)
                    })
                })
                .await;
            let key: runtime::PanelKey = (slot.as_str(), entity_id, viewer, locale.to_owned());
            match res {
                Ok(Some(panel)) => {
                    let view = panel_view(&p.id, panel);
                    if let Ok(mut m) = p.last_panels.lock() {
                        if m.len() >= PANEL_CACHE_MAX {
                            m.clear();
                        }
                        m.insert(key, (Instant::now(), view.clone()));
                    }
                    out.push(view);
                }
                Err(CallError::Busy) => {
                    let last = p.last_panels.lock().ok().and_then(|m| m.get(&key).cloned());
                    if let Some((at, view)) = last {
                        let secs = u32::try_from(at.elapsed().as_secs()).unwrap_or(u32::MAX);
                        out.push(view.aged(secs));
                    }
                }
                Ok(None) => {
                    if let Ok(mut m) = p.last_panels.lock() {
                        m.remove(&key);
                    }
                }
                Err(_) => {}
            }
        }
        out
    }

    /// Clic en un botón de un panel.
    pub async fn action(
        &self,
        plugin_id: &str,
        action_id: &str,
        payload: Option<String>,
        viewer: Option<i64>,
    ) -> Result<(), CallError> {
        let (id, action) = (plugin_id.to_owned(), action_id.to_owned());
        self.blocking(plugin_id, Timeout::Interactive, move |sh, t| {
            sh.call(&id, t, 0, |store, b| {
                b.raidmgr_plugin_handler().call_on_action(
                    store,
                    &action,
                    payload.as_deref(),
                    viewer,
                )
            })
        })
        .await
    }

    /// Webhook entrante en `/plugins/<id>/hook/...`.
    pub async fn hook(
        &self,
        plugin_id: &str,
        method: &str,
        path: &str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Result<HookResponse, CallError> {
        let id = plugin_id.to_owned();
        let base = self.shared.as_ref().map_or_else(String::new, |sh| {
            format!(
                "{}/plugins/{plugin_id}/hook",
                sh.cfg.public_url.trim_end_matches('/')
            )
        });
        let mut headers: Vec<wit::HttpHeader> = headers
            .into_iter()
            .filter(|(name, _)| !name.eq_ignore_ascii_case(HOOK_BASE_HEADER))
            .map(|(name, value)| wit::HttpHeader { name, value })
            .collect();
        headers.push(wit::HttpHeader {
            name: HOOK_BASE_HEADER.to_owned(),
            value: base,
        });
        let req = wit::HttpRequest {
            method: method.to_owned(),
            url: path.to_owned(),
            headers,
            body,
        };
        self.blocking(plugin_id, Timeout::Interactive, move |sh, t| {
            sh.call(&id, t, 0, |store, b| {
                b.raidmgr_plugin_handler().call_on_http(store, &req).map(Ok)
            })
        })
        .await
        .map(hook_response)
    }

    /// Relee el estado del plugin en la BD y descarta su instancia (se recrea con la config nueva).
    pub async fn reload(&self, plugin_id: &str) {
        let Some(sh) = &self.shared else { return };
        let Some(p) = sh.get(plugin_id) else { return };
        let enabled = raidmgr_db::plugins::get(&sh.db.read, plugin_id)
            .await
            .ok()
            .flatten()
            .is_some_and(|r| r.enabled);
        p.enabled.store(enabled, Ordering::Relaxed);
        p.login_ready
            .store(runtime::login_ready(&sh.db, &p).await, Ordering::Relaxed);
        if let Ok(mut g) = p.instance.lock() {
            *g = None;
        }
        if let Ok(mut g) = p.render.lock() {
            *g = None;
        }
    }

    /// Plugins activos suscritos a un tipo de evento. Un plugin nunca recibe sus propios eventos.
    pub fn subscribers(&self, kind: &str, origin: Option<&str>) -> Vec<String> {
        let Some(sh) = &self.shared else {
            return Vec::new();
        };
        sh.all()
            .into_iter()
            .filter(|p| {
                p.enabled.load(Ordering::Relaxed)
                    && p.manifest.subscribes(kind)
                    && Some(p.id.as_str()) != origin
            })
            .map(|p| p.id.clone())
            .collect()
    }

    /// Entrega un evento a un plugin (`on-event`).
    pub async fn deliver(&self, plugin_id: &str, event: &OutboxEvent) -> Result<(), CallError> {
        let (id, ev) = (plugin_id.to_owned(), core_event(event));
        self.blocking(plugin_id, Timeout::Job, move |sh, t| {
            sh.call(&id, t, 0, |store, b| {
                b.raidmgr_plugin_handler().call_on_event(store, &ev)
            })
        })
        .await
    }

    /// Ejecuta una tarea programada (`on-schedule`).
    pub async fn run_job(&self, plugin_id: &str, job: &str) -> Result<(), CallError> {
        let (id, job) = (plugin_id.to_owned(), job.to_owned());
        self.blocking(plugin_id, Timeout::Job, move |sh, t| {
            sh.call(&id, t, 0, |store, b| {
                b.raidmgr_plugin_handler().call_on_schedule(store, &job)
            })
        })
        .await
    }

    /// ¿Hay clave para cifrar y leer secretos (`RAIDMGR_SECRET_KEY`)? Sin ella, los plugins
    /// que usan secretos fallan.
    pub fn has_secret_key(&self) -> bool {
        self.shared.as_ref().is_some_and(|s| s.secret_key.is_some())
    }

    /// Texto de un aviso creado por un plugin (`plugin-<editor>-<nombre>-<kind>`), sacado de
    /// los `.ftl` del propio plugin. `None` si la clave no es de un plugin cargado o no la tiene.
    pub fn plugin_text(&self, lang: &str, key: &str, args: &[(&str, String)]) -> Option<String> {
        let rest = key.strip_prefix("plugin-")?;
        self.shared.as_ref()?.all().into_iter().find_map(|p| {
            let kind = rest
                .strip_prefix(&p.id.replace('/', "-"))?
                .strip_prefix('-')?;
            p.texts.get(lang, kind, args)
        })
    }

    /// Periodo de una tarea programada según el manifiesto (ms).
    pub fn job_every(&self, plugin_id: &str, job: &str) -> Option<i64> {
        let p = self.shared.as_ref()?.get(plugin_id)?;
        p.manifest
            .schedule
            .iter()
            .find(|s| s.job == job)
            .and_then(|s| manifest::parse_every(&s.every))
    }
}

#[derive(Clone, Copy)]
enum Timeout {
    Interactive,
    Job,
}
