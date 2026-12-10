//! Recuperar la contraseña (D-98).
//!
//! - "He olvidado la contraseña": usuario o correo → si la cuenta tiene correo y hay un plugin de
//!   correo (`write:email`, p. ej. Resend), le llega un enlace de un solo uso (1 h). La respuesta
//!   es siempre la misma, exista o no la cuenta, para no desvelar quién está registrado.
//! - Sin correo: un oficial crea el enlace en Administración → Usuarios y se lo pasa a mano (24 h).
//! - El enlace abre un formulario de contraseña nueva; al guardarla se cierran todas las sesiones
//!   de esa persona y entra directamente.

use askama::Template;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use raidmgr_db::{Actor, password_reset, users};
use raidmgr_domain::DomainError;
use raidmgr_domain::account::{username_key, validate_password};
use serde::Deserialize;

use crate::AppState;
use crate::error::AppResult;
use crate::i18n::Tr;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Formulario "usuario o correo".
    Forgot,
    /// No hay plugin de correo: solo puede ayudar un oficial.
    NoEmail,
    /// Enviado (o no: la respuesta es la misma).
    Sent,
    /// Formulario de contraseña nueva.
    Reset,
    /// Enlace caducado o ya usado.
    Expired,
}

#[derive(Template)]
#[template(path = "password.html")]
struct PasswordPage {
    tr: Tr,
    asset_v: &'static str,
    mode: Mode,
    token: String,
    error: Option<String>,
}

impl PasswordPage {
    fn icon(&self, name: &str) -> String {
        format!(
            r#"<svg class="i" aria-hidden="true" focusable="false"><use href="/assets/icons.svg?v={}#{name}"></use></svg>"#,
            self.asset_v
        )
    }
    fn is(&self, m: &str) -> bool {
        let cur = match self.mode {
            Mode::Forgot => "forgot",
            Mode::NoEmail => "no-email",
            Mode::Sent => "sent",
            Mode::Reset => "reset",
            Mode::Expired => "expired",
        };
        cur == m
    }
}

fn render(
    st: &AppState,
    headers: &HeaderMap,
    mode: Mode,
    token: &str,
    error: Option<&DomainError>,
) -> AppResult<Response> {
    let tr = super::auth::lang(st, headers);
    let status = error.map_or(StatusCode::OK, |e| {
        StatusCode::from_u16(e.http_status()).unwrap_or(StatusCode::UNPROCESSABLE_ENTITY)
    });
    let page = PasswordPage {
        error: error.map(|e| tr.error(e)),
        tr,
        asset_v: crate::assets::VERSION.as_str(),
        mode,
        token: token.to_owned(),
    };
    Ok((status, Html(page.render()?)).into_response())
}

pub async fn forgot_page(State(st): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    let mode = if st.host.email_provider().is_some() {
        Mode::Forgot
    } else {
        Mode::NoEmail
    };
    render(&st, &headers, mode, "", None)
}

#[derive(Deserialize)]
pub struct ForgotForm {
    who: String,
}

pub async fn forgot(
    State(st): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<ForgotForm>,
) -> AppResult<Response> {
    if st.host.email_provider().is_none() {
        return render(&st, &headers, Mode::NoEmail, "", None);
    }
    // Pocos intentos por cuenta: nadie puede llenar de correos el buzón de otro.
    let key = format!("reset:{}", username_key(&f.who));
    if !st.limiter.allowed(&key) {
        return render(
            &st,
            &headers,
            Mode::Forgot,
            "",
            Some(&DomainError::TooManyAttempts),
        );
    }
    st.limiter.failed(&key);
    if let Some((user_id, Some(to), locale)) = users::by_login_or_email(&st.db.read, &f.who).await?
    {
        let sys = Actor::system();
        let mut tx = st.db.begin(&sys).await?;
        let token =
            password_reset::create(&mut tx, user_id, None, password_reset::EMAIL_TTL_MS).await?;
        tx.commit(&st.db).await?;
        let name = users::get(&st.db.read, user_id)
            .await?
            .map_or_default(|u| u.display());
        let tr = locale.map_or_else(|| super::auth::lang(&st, &headers), |l| Tr::new(&l));
        let email = reset_email(&tr, &st.cfg.public_url, &token, &name, to)?;
        // El envío llama a un servicio externo: no se hace esperar a la página.
        let host = st.host.clone();
        tokio::spawn(async move {
            match host.send_email(&email).await {
                Ok(plugin) => {
                    tracing::info!(user_id, plugin = %plugin, "correo para cambiar la contraseña enviado");
                }
                Err(e) => {
                    tracing::warn!(user_id, error = ?e, "no se pudo enviar el correo para cambiar la contraseña");
                }
            }
        });
    }
    render(&st, &headers, Mode::Sent, "", None)
}

#[derive(Template)]
#[template(path = "email_reset.html")]
struct ResetEmailHtml<'a> {
    lang: &'a str,
    hello: String,
    body: String,
    button: String,
    ignore: String,
    link: &'a str,
}

fn reset_email(
    tr: &Tr,
    public_url: &str,
    token: &str,
    name: &str,
    to: String,
) -> AppResult<raidmgr_plugin_host::Email> {
    let link = format!(
        "{}/password/reset/{token}",
        public_url.trim_end_matches('/')
    );
    let hello = tr.t1("email-reset-hello", "name", name);
    let body = tr.t("email-reset-body");
    let ignore = tr.t("email-reset-ignore");
    let text = format!("{hello}\n\n{body}\n\n{link}\n\n{ignore}\n");
    let html = ResetEmailHtml {
        lang: tr.lang,
        button: tr.t("email-reset-button"),
        hello,
        body,
        ignore,
        link: &link,
    }
    .render()?;
    Ok(raidmgr_plugin_host::Email {
        to,
        subject: tr.t("email-reset-subject"),
        text,
        html,
    })
}

pub async fn reset_page(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(token): Path<String>,
) -> AppResult<Response> {
    let valid = password_reset::peek(&st.db.read, &token, raidmgr_db::now_ms())
        .await?
        .is_some();
    let mode = if valid { Mode::Reset } else { Mode::Expired };
    render(&st, &headers, mode, &token, None)
}

#[derive(Deserialize)]
pub struct ResetForm {
    password: String,
    password2: String,
}

pub async fn reset(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path(token): Path<String>,
    Form(f): Form<ResetForm>,
) -> AppResult<Response> {
    let checks = validate_password(&f.password).and_then(|()| {
        if f.password == f.password2 {
            Ok(())
        } else {
            Err(DomainError::PasswordMismatch)
        }
    });
    if let Err(e) = checks {
        return render(&st, &headers, Mode::Reset, &token, Some(&e));
    }
    let Some(user_id) = password_reset::peek(&st.db.read, &token, raidmgr_db::now_ms()).await?
    else {
        return render(&st, &headers, Mode::Expired, "", None);
    };
    let user = users::get(&st.db.read, user_id)
        .await?
        .ok_or(DomainError::NotFound)?;
    let hash = crate::password::hash(f.password).await?;
    let actor = Actor::user(user_id, st.cfg.is_developer(&user), None);
    let mut tx = st.db.begin(&actor).await?;
    match password_reset::consume(&mut tx, &token).await {
        Ok(_) => {}
        Err(raidmgr_db::DbError::Domain(DomainError::ResetLinkExpired)) => {
            return render(&st, &headers, Mode::Expired, "", None);
        }
        Err(e) => return Err(e.into()),
    }
    // Sin sesión que conservar: se cierran todas (por si alguien más tenía la cuenta abierta).
    users::set_password(&mut tx, user_id, &hash, None).await?;
    tx.commit(&st.db).await?;
    tracing::info!(user_id, "contraseña cambiada con un enlace");
    super::auth::login_and_go(&st, user_id, "/").await
}
