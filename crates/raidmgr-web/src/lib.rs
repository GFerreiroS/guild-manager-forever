//! Web del Raid Manager: HTML del servidor (Askama + htmx), SSE, cuentas propias y logins
//! externos por plugin, permisos en un único módulo (`raidmgr_domain::permissions`), "ver como"
//! y API `/v1`. El core no llama a ningún servicio externo (salvo el `git clone` de un
//! marketplace de plugins cuando lo pide el GM, D-101).

pub mod assets;
pub mod ctx;
pub mod error;
pub mod i18n;
pub mod limiter;
pub mod page;
pub mod password;
pub mod routes;
pub mod util;

use std::sync::Arc;

use axum::Router;
use axum::extract::{Request, State};
use axum::http::{HeaderName, HeaderValue, Method, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use raidmgr_db::Db;
use raidmgr_domain::DomainError;
use tower_http::compression::CompressionLayer;
use tower_http::request_id::{MakeRequestUuid, PropagateRequestIdLayer, SetRequestIdLayer};
use tower_http::set_header::SetResponseHeaderLayer;
use tower_http::trace::TraceLayer;

/// Configuración que necesita la web (la arma el binario desde `config.toml` y el entorno).
#[derive(Debug, Clone)]
pub struct WebConfig {
    pub public_url: String,
    pub region: String,
    /// Slug de la guild por defecto (de `config.toml`) hasta que se configure en la web.
    pub guild_slug: String,
    /// Nombres de usuario con rol desarrollador, en minúsculas (ver [`WebConfig::new_developers`]).
    pub developers: Vec<String>,
    pub session_ttl_days: i64,
    pub allowed_sizes: Vec<u32>,
    pub materialize_weeks: u32,
    pub fallback_locale: String,
    /// Clave para cifrar los secretos de los plugins (`Debug` no la muestra).
    pub secret_key: Option<raidmgr_plugin_host::SecretKey>,
    /// Carpeta de las copias de seguridad diarias (`None`: desactivadas). Solo para enseñarlas.
    pub backup_dir: Option<std::path::PathBuf>,
}

impl WebConfig {
    pub fn secure_cookies(&self) -> bool {
        self.public_url.starts_with("https://")
    }

    /// Normaliza la lista `security.developers` (nombres de usuario) a sus claves en minúsculas.
    pub fn new_developers(names: &[String]) -> Vec<String> {
        names
            .iter()
            .map(|n| raidmgr_domain::account::username_key(n))
            .filter(|n| !n.is_empty())
            .collect()
    }

    /// ¿Es desarrollador? Solo cuentas activas cuyo nombre está en `security.developers`.
    pub fn is_developer(&self, user: &raidmgr_db::users::User) -> bool {
        user.is_active()
            && user
                .username_key()
                .is_some_and(|k| self.developers.contains(&k))
    }
}

/// Estado compartido por todas las rutas.
#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub cfg: Arc<WebConfig>,
    pub host: Arc<raidmgr_plugin_host::Host>,
    pub limiter: Arc<limiter::LoginLimiter>,
}

impl std::fmt::Debug for AppState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AppState").finish_non_exhaustive()
    }
}

const CSP: &str = "default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' https: data:; \
connect-src 'self'; font-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'; object-src 'none'";

/// Monta el router completo con sus capas.
pub fn router(state: AppState) -> Router {
    let request_id = HeaderName::from_static("x-request-id");
    routes::routes()
        .layer(middleware::from_fn_with_state(state.clone(), check_origin))
        .layer(middleware::from_fn_with_state(state.clone(), error::render_errors))
        .layer(SetResponseHeaderLayer::if_not_present(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP)))
        .layer(SetResponseHeaderLayer::overriding(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff")))
        .layer(SetResponseHeaderLayer::overriding(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY")))
        .layer(SetResponseHeaderLayer::overriding(header::REFERRER_POLICY, HeaderValue::from_static("same-origin")))
        .layer(CompressionLayer::new())
        .layer(PropagateRequestIdLayer::new(request_id.clone()))
        .layer(TraceLayer::new_for_http().make_span_with(|req: &Request| {
            let id = req.headers().get("x-request-id").and_then(|v| v.to_str().ok()).unwrap_or("-");
            tracing::info_span!("http", method = %req.method(), path = %req.uri().path(), request_id = %id)
        }))
        .layer(SetRequestIdLayer::new(request_id, MakeRequestUuid))
        .with_state(state)
}

/// CSRF: además de `SameSite=Lax`, toda escritura debe venir de nuestro propio origen.
async fn check_origin(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    // Los webhooks de plugins (Discord…) llegan de fuera y se autentican por su cuenta.
    if safe || req.uri().path().contains("/hook/") {
        return next.run(req).await;
    }
    if let Some(origin) = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
    {
        let host = req
            .headers()
            .get(header::HOST)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        let origin_host = origin.split_once("://").map_or(origin, |(_, h)| h);
        let public = st.cfg.public_url.trim_end_matches('/');
        if origin_host != host && origin != public {
            tracing::warn!(origin, host, "petición de otro origen rechazada");
            return error::AppError::Domain(DomainError::Forbidden).into_response();
        }
    }
    next.run(req).await
}
