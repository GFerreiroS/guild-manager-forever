//! Errores de las rutas. El texto se pinta en el idioma de quien mira en el middleware
//! [`render_errors`], que sabe si la petición es de htmx (fragmento) o normal (página).

use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Redirect, Response};
use raidmgr_db::DbError;
use raidmgr_domain::DomainError;

use crate::i18n::Tr;
use crate::util::{cookie, escape};

#[derive(Debug)]
pub enum AppError {
    Domain(DomainError),
    /// Hace falta iniciar sesión.
    Login,
    /// La guild no está configurada aún.
    Setup,
    Internal(String),
}

pub type AppResult<T> = Result<T, AppError>;

impl From<DomainError> for AppError {
    fn from(e: DomainError) -> Self {
        Self::Domain(e)
    }
}

impl From<DbError> for AppError {
    fn from(e: DbError) -> Self {
        match e {
            DbError::Domain(d) => Self::Domain(d),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<askama::Error> for AppError {
    fn from(e: askama::Error) -> Self {
        Self::Internal(format!("plantilla: {e}"))
    }
}

/// Lo que el middleware necesita para pintar el error.
#[derive(Debug, Clone)]
pub struct ErrorInfo {
    pub error: Option<DomainError>,
    pub key: &'static str,
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, info) = match self {
            Self::Login => {
                let mut r = Redirect::to("/login").into_response();
                r.headers_mut()
                    .insert("HX-Redirect", HeaderValue::from_static("/login"));
                return r;
            }
            Self::Setup => {
                let mut r = Redirect::to("/setup").into_response();
                r.headers_mut()
                    .insert("HX-Redirect", HeaderValue::from_static("/setup"));
                return r;
            }
            Self::Domain(e) => (
                StatusCode::from_u16(e.http_status()).unwrap_or(StatusCode::UNPROCESSABLE_ENTITY),
                ErrorInfo {
                    key: e.fluent_key(),
                    error: Some(e),
                },
            ),
            Self::Internal(msg) => {
                tracing::error!(error = %msg, "error interno");
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    ErrorInfo {
                        error: None,
                        key: "err-internal",
                    },
                )
            }
        };
        let mut r = status.into_response();
        r.extensions_mut().insert(info);
        r
    }
}

/// Idioma para pintar errores sin cargar la sesión: cookie `rm_lang`, luego `Accept-Language`.
pub fn request_lang(req: &Request) -> &'static str {
    if let Some(l) = cookie(req.headers(), "rm_lang").filter(|l| !l.is_empty()) {
        return Tr::new(&l).lang;
    }
    req.headers()
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .and_then(Tr::from_accept_language)
        .unwrap_or("en")
}

/// Idioma del usuario con sesión (su idioma, luego el de la guild); solo se consulta al pintar
/// un error, así que no cuesta nada en las respuestas normales.
async fn session_lang(st: &crate::AppState, headers: &axum::http::HeaderMap) -> Option<String> {
    if let Some(l) = cookie(headers, "rm_lang").filter(|l| !l.is_empty()) {
        return Some(l);
    }
    let token = cookie(headers, crate::ctx::SESSION_COOKIE)?;
    let session = raidmgr_db::sessions::get(&st.db.read, &token, raidmgr_db::now_ms())
        .await
        .ok()??;
    let user = raidmgr_db::users::get(&st.db.read, session.user_id)
        .await
        .ok()??;
    if let Some(l) = user.locale {
        return Some(l);
    }
    raidmgr_db::guild::settings(&st.db.read)
        .await
        .ok()?
        .map(|g| g.default_locale)
}

/// Pinta las respuestas que llevan [`ErrorInfo`].
pub async fn render_errors(
    axum::extract::State(st): axum::extract::State<crate::AppState>,
    req: Request,
    next: Next,
) -> Response {
    let headers = req.headers().clone();
    let fallback = request_lang(&req);
    let htmx = req.headers().contains_key("HX-Request");
    let api = req.uri().path().starts_with("/v1/");
    let resp = next.run(req).await;
    let is_error =
        resp.extensions().get::<ErrorInfo>().is_some() || (api && resp.status().is_redirection());
    if !is_error {
        return resp;
    }
    let lang = session_lang(&st, &headers).await;
    let tr = Tr::new(lang.as_deref().unwrap_or(fallback));
    if api {
        return api_error(&tr, resp);
    }
    let Some(info) = resp.extensions().get::<ErrorInfo>().cloned() else {
        return resp;
    };
    let msg = match &info.error {
        Some(e) => tr.error(e),
        None => tr.t(info.key),
    };
    if htmx {
        // htmx no cambia el DOM con 4xx/5xx: se responde 200 y se pinta en la zona de avisos.
        let body = format!(
            r#"<div class="flash error" role="alert">{}</div>"#,
            escape(&msg)
        );
        let mut r = (
            StatusCode::OK,
            [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
            body,
        )
            .into_response();
        r.headers_mut()
            .insert("HX-Retarget", HeaderValue::from_static("#flash"));
        r.headers_mut()
            .insert("HX-Reswap", HeaderValue::from_static("innerHTML"));
        return r;
    }
    let title = escape(&tr.t("error-title"));
    let back = escape(&tr.t("error-back"));
    let body = format!(
        r#"<!doctype html><html lang="{lang}"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title><link rel="stylesheet" href="/assets/app.css?v={v}"></head><body><main class="narrow"><h1>{title}</h1><p class="flash error" role="alert">{msg}</p><p><a href="/">{back}</a></p></main></body></html>"#,
        lang = tr.lang,
        v = *crate::assets::VERSION,
        msg = escape(&msg),
    );
    (
        resp.status(),
        [(header::CONTENT_TYPE, "text/html; charset=utf-8")],
        body,
    )
        .into_response()
}

/// En `/v1` los errores van en JSON: `{"error": "<clave>", "message": "<texto>"}`.
fn api_error(tr: &Tr, resp: Response) -> Response {
    let (status, key, msg) = if let Some(info) = resp.extensions().get::<ErrorInfo>() {
        let msg = info
            .error
            .as_ref()
            .map_or_else(|| tr.t(info.key), |e| tr.error(e));
        (resp.status(), info.key, msg)
    } else if resp
        .headers()
        .get(header::LOCATION)
        .is_some_and(|l| l == "/login" || l == "/setup")
    {
        // Sin sesión (o sin guild configurada) no se redirige: 401.
        (StatusCode::UNAUTHORIZED, "err-login", tr.t("err-login"))
    } else {
        return resp;
    };
    let body = serde_json::json!({ "error": key, "message": msg });
    (status, axum::Json(body)).into_response()
}
