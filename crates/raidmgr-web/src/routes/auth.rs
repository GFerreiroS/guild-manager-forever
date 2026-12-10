//! Entrada: cuentas propias (usuario y contraseña; el registro espera la aprobación de un oficial)
//! y logins externos que aportan plugins con la capacidad `identity` (D-71 revisada).
//!
//! El core no llama a ningún servicio externo: Battle.net, Discord, etc. son plugins. Un plugin
//! solo confirma «este navegador es dueño de esta cuenta externa»; las sesiones, las cuentas y la
//! aprobación las decide siempre el core.

use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{Html, IntoResponse, Redirect, Response};
use raidmgr_db::users::User;
use raidmgr_db::{Actor, external_login, sessions, users};
use raidmgr_domain::account::{
    normalize_email, username_from_display, username_key, validate_password, validate_username,
};
use raidmgr_domain::{AccountStatus, DomainError};
use serde::Deserialize;

use crate::AppState;
use crate::ctx::{Ctx, SESSION_COOKIE};
use crate::error::{AppError, AppResult};
use crate::i18n::Tr;
use crate::password;
use crate::util::{cookie, set_cookie};

/// Cookie que ata un login externo al navegador que lo empezó.
const EXT_COOKIE: &str = "rm_ext";
const EXT_TTL_MS: i64 = 10 * 60_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Login,
    Register,
    Pending,
}

#[derive(Template)]
#[template(path = "login.html")]
struct LoginPage {
    tr: Tr,
    asset_v: &'static str,
    mode: Mode,
    providers: Vec<(String, String)>,
    username: String,
    email: String,
    error: Option<String>,
}

impl LoginPage {
    fn icon(&self, name: &str) -> String {
        format!(
            r#"<svg class="i" aria-hidden="true" focusable="false"><use href="/assets/icons.svg?v={}#{name}"></use></svg>"#,
            self.asset_v
        )
    }
    fn is_register(&self) -> bool {
        self.mode == Mode::Register
    }
    fn is_pending(&self) -> bool {
        self.mode == Mode::Pending
    }
}

/// Idioma sin sesión: cookie `rm_lang` → `Accept-Language` → el de reserva.
pub(crate) fn lang(st: &AppState, headers: &HeaderMap) -> Tr {
    if let Some(l) = cookie(headers, "rm_lang").filter(|l| !l.is_empty()) {
        return Tr::new(&l);
    }
    let l = headers
        .get(header::ACCEPT_LANGUAGE)
        .and_then(|v| v.to_str().ok())
        .and_then(Tr::from_accept_language)
        .unwrap_or(&st.cfg.fallback_locale);
    Tr::new(l)
}

fn page(
    st: &AppState,
    headers: &HeaderMap,
    mode: Mode,
    username: &str,
    error: Option<&DomainError>,
) -> AppResult<Response> {
    page_with_email(st, headers, mode, username, "", error)
}

fn page_with_email(
    st: &AppState,
    headers: &HeaderMap,
    mode: Mode,
    username: &str,
    email: &str,
    error: Option<&DomainError>,
) -> AppResult<Response> {
    let tr = lang(st, headers);
    let status = error.map_or(StatusCode::OK, |e| {
        StatusCode::from_u16(e.http_status()).unwrap_or(StatusCode::UNPROCESSABLE_ENTITY)
    });
    let page = LoginPage {
        error: error.map(|e| tr.error(e)),
        tr,
        asset_v: crate::assets::VERSION.as_str(),
        mode,
        providers: st.host.identity_providers(),
        username: username.to_owned(),
        email: email.to_owned(),
    };
    Ok((status, Html(page.render()?)).into_response())
}

pub async fn login_page(State(st): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    page(&st, &headers, Mode::Login, "", None)
}

pub async fn register_page(State(st): State<AppState>, headers: HeaderMap) -> AppResult<Response> {
    page(&st, &headers, Mode::Register, "", None)
}

#[derive(Deserialize)]
pub struct LoginForm {
    username: String,
    password: String,
}

pub async fn login(
    State(st): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<LoginForm>,
) -> AppResult<Response> {
    let key = username_key(&f.username);
    if !st.limiter.allowed(&key) {
        tracing::warn!("login bloqueado por demasiados intentos");
        return page(
            &st,
            &headers,
            Mode::Login,
            &f.username,
            Some(&DomainError::TooManyAttempts),
        );
    }
    let creds = users::credentials(&st.db.read, &f.username).await?;
    let ok = password::verify(
        creds.as_ref().and_then(|c| c.password_hash.clone()),
        f.password,
    )
    .await?;
    let Some(creds) = creds.filter(|_| ok) else {
        st.limiter.failed(&key);
        return page(
            &st,
            &headers,
            Mode::Login,
            &f.username,
            Some(&DomainError::InvalidCredentials),
        );
    };
    st.limiter.succeeded(&key);
    match creds.status.parse::<AccountStatus>()? {
        AccountStatus::Active => {}
        // Un desarrollador de config.toml no espera aprobación (p. ej. se registró antes de
        // estar en la lista): se aprueba al entrar con su contraseña, y queda auditado.
        AccountStatus::Pending if st.cfg.developers.contains(&key) => {
            let sys = Actor::system();
            let mut tx = st.db.begin(&sys).await?;
            users::decide(&mut tx, creds.user_id, true).await?;
            tx.commit(&st.db).await?;
            tracing::info!(user_id = creds.user_id, "desarrollador aprobado al entrar");
        }
        AccountStatus::Pending => return page(&st, &headers, Mode::Pending, "", None),
        AccountStatus::Rejected => {
            return page(
                &st,
                &headers,
                Mode::Login,
                &f.username,
                Some(&DomainError::AccountInactive),
            );
        }
    }
    record_login(&st, creds.user_id, "password").await?;
    session_response(&st, creds.user_id, "/").await
}

#[derive(Deserialize)]
pub struct RegisterForm {
    username: String,
    password: String,
    password2: String,
    #[serde(default)]
    email: String,
}

pub async fn register(
    State(st): State<AppState>,
    headers: HeaderMap,
    Form(f): Form<RegisterForm>,
) -> AppResult<Response> {
    let username = f.username.trim().to_owned();
    let email = f.email.trim().to_owned();
    let checks = validate_username(&username)
        .and_then(|()| validate_password(&f.password))
        .and_then(|()| {
            if f.password == f.password2 {
                Ok(())
            } else {
                Err(DomainError::PasswordMismatch)
            }
        })
        .and_then(|()| {
            if email.is_empty() {
                Ok(())
            } else {
                normalize_email(&email).map(|_| ())
            }
        });
    if let Err(e) = checks {
        return page_with_email(&st, &headers, Mode::Register, &username, &email, Some(&e));
    }
    if users::username_taken(&st.db.read, &username).await? {
        return page(
            &st,
            &headers,
            Mode::Register,
            &username,
            Some(&DomainError::UsernameTaken),
        );
    }
    let hash = password::hash(f.password).await?;
    // Los desarrolladores de config.toml entran sin esperar: si no, nadie podría aprobar a nadie.
    let developer = st.cfg.developers.contains(&username_key(&username));
    let status = if developer {
        AccountStatus::Active
    } else {
        AccountStatus::Pending
    };
    let sys = Actor::system();
    let mut tx = st.db.begin(&sys).await?;
    let user = match users::register(&mut tx, &username, Some(&hash), status, "password").await {
        Ok(u) => u,
        Err(raidmgr_db::DbError::Domain(e)) => {
            return page_with_email(&st, &headers, Mode::Register, &username, &email, Some(&e));
        }
        Err(e) => return Err(e.into()),
    };
    if !email.is_empty() {
        match users::set_email(&mut tx, user.id, Some(&email)).await {
            Ok(()) => {}
            Err(raidmgr_db::DbError::Domain(e)) => {
                return page_with_email(&st, &headers, Mode::Register, &username, &email, Some(&e));
            }
            Err(e) => return Err(e.into()),
        }
    }
    tx.commit(&st.db).await?;
    tracing::info!(user_id = user.id, developer, "cuenta registrada");
    if developer {
        record_login(&st, user.id, "password").await?;
        return session_response(&st, user.id, "/").await;
    }
    page(&st, &headers, Mode::Pending, "", None)
}

/// Audita el login como el propio usuario.
async fn record_login(st: &AppState, user_id: i64, method: &str) -> AppResult<()> {
    let user = users::get(&st.db.read, user_id)
        .await?
        .ok_or(DomainError::NotFound)?;
    let actor = Actor::user(user_id, st.cfg.is_developer(&user), None);
    let mut tx = st.db.begin(&actor).await?;
    users::record_login(&mut tx, user_id, method).await?;
    tx.commit(&st.db).await?;
    Ok(())
}

fn add_cookie(r: &mut Response, c: &str) -> AppResult<()> {
    r.headers_mut().append(
        header::SET_COOKIE,
        HeaderValue::from_str(c).map_err(|e| AppError::Internal(e.to_string()))?,
    );
    Ok(())
}

/// Audita el login y abre una sesión (p. ej. tras poner una contraseña nueva con un enlace).
pub(crate) async fn login_and_go(st: &AppState, user_id: i64, to: &str) -> AppResult<Response> {
    record_login(st, user_id, "password-reset").await?;
    session_response(st, user_id, to).await
}

async fn session_response(st: &AppState, user_id: i64, to: &str) -> AppResult<Response> {
    let ttl_ms = st.cfg.session_ttl_days * 86_400_000;
    let token = sessions::create(st.db.write_pool(), user_id, raidmgr_db::now_ms(), ttl_ms).await?;
    let user = users::get(&st.db.read, user_id)
        .await?
        .ok_or(DomainError::NotFound)?;
    let mut r = Redirect::to(to).into_response();
    let secure = st.cfg.secure_cookies();
    let max_age = st.cfg.session_ttl_days * 86_400;
    add_cookie(
        &mut r,
        &set_cookie(SESSION_COOKIE, &token, max_age, secure, true),
    )?;
    add_cookie(&mut r, &set_cookie(EXT_COOKIE, "", 0, secure, true))?;
    add_cookie(
        &mut r,
        &set_cookie(
            "rm_lang",
            user.locale.as_deref().unwrap_or(""),
            max_age,
            secure,
            false,
        ),
    )?;
    Ok(r)
}

// ---------------------------------------------------------------------------
// Logins externos (plugins con la capacidad `identity`)
// ---------------------------------------------------------------------------

/// Sesión válida del navegador, si la hay.
async fn current_session(
    st: &AppState,
    headers: &HeaderMap,
) -> AppResult<Option<sessions::Session>> {
    let Some(token) = cookie(headers, SESSION_COOKIE) else {
        return Ok(None);
    };
    Ok(sessions::get(&st.db.read, &token, raidmgr_db::now_ms()).await?)
}

/// Empieza un login (o, con sesión, una vinculación) con el plugin `editor/nombre`.
pub async fn external_start(
    State(st): State<AppState>,
    headers: HeaderMap,
    Path((editor, name)): Path<(String, String)>,
) -> AppResult<Response> {
    let provider = format!("{editor}/{name}");
    if !st
        .host
        .identity_providers()
        .iter()
        .any(|(id, _)| *id == provider)
    {
        return Err(DomainError::PluginUnavailable.into());
    }
    let link_user = match current_session(&st, &headers).await? {
        Some(s) if s.view_as_user_id.is_some() => return Err(DomainError::ReadOnlyViewAs.into()),
        Some(s) => Some(s.user_id),
        None => None,
    };
    let state = external_login::start(
        st.db.write_pool(),
        &provider,
        link_user,
        raidmgr_db::now_ms(),
        EXT_TTL_MS,
    )
    .await?;
    let mut r =
        Redirect::to(&format!("/plugins/{provider}/hook/login?state={state}")).into_response();
    add_cookie(
        &mut r,
        &set_cookie(
            EXT_COOKIE,
            &state,
            EXT_TTL_MS / 1000,
            st.cfg.secure_cookies(),
            true,
        ),
    )?;
    Ok(r)
}

#[derive(Deserialize)]
pub struct FinishQuery {
    token: String,
}

/// Vuelta de un login externo: el plugin ya confirmó la cuenta y redirige aquí.
pub async fn external_finish(
    State(st): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<FinishQuery>,
) -> AppResult<Response> {
    let state = cookie(&headers, EXT_COOKIE).ok_or(DomainError::LoginExpired)?;
    let done =
        external_login::take(st.db.write_pool(), &state, &q.token, raidmgr_db::now_ms()).await?;
    let display = done.display_name.as_deref();

    // Vincular a la cuenta con la que se empezó.
    if let Some(user_id) = done.link_user_id {
        let user = users::get(&st.db.read, user_id)
            .await?
            .filter(User::is_active)
            .ok_or(DomainError::AccountInactive)?;
        let actor = Actor::user(user_id, st.cfg.is_developer(&user), None);
        let mut tx = st.db.begin(&actor).await?;
        users::link_identity(&mut tx, user_id, &done.provider, &done.account_id, display).await?;
        tx.commit(&st.db).await?;
        let mut r = Redirect::to("/profile").into_response();
        add_cookie(
            &mut r,
            &set_cookie(EXT_COOKIE, "", 0, st.cfg.secure_cookies(), true),
        )?;
        return Ok(r);
    }

    // Entrar con una cuenta ya vinculada.
    if let Some(user_id) = users::by_identity(&st.db.read, &done.provider, &done.account_id).await?
    {
        let user = users::get(&st.db.read, user_id)
            .await?
            .ok_or(DomainError::NotFound)?;
        match user.status.parse::<AccountStatus>()? {
            AccountStatus::Pending => return page(&st, &headers, Mode::Pending, "", None),
            AccountStatus::Rejected => return Err(DomainError::AccountInactive.into()),
            AccountStatus::Active if user.anonymized_at.is_some() => {
                return Err(DomainError::AccountInactive.into());
            }
            AccountStatus::Active => {}
        }
        let actor = Actor::user(user_id, st.cfg.is_developer(&user), None);
        let mut tx = st.db.begin(&actor).await?;
        users::touch_identity(&mut tx, &done.provider, &done.account_id, display).await?;
        users::record_login(&mut tx, user_id, &done.provider).await?;
        tx.commit(&st.db).await?;
        return session_response(&st, user_id, "/").await;
    }

    // Cuenta externa nueva: registro pendiente de aprobación, sin contraseña.
    let username = free_username(&st, display.unwrap_or_default()).await?;
    let sys = Actor::system();
    let mut tx = st.db.begin(&sys).await?;
    let user = users::register(
        &mut tx,
        &username,
        None,
        AccountStatus::Pending,
        &done.provider,
    )
    .await?;
    users::link_identity(&mut tx, user.id, &done.provider, &done.account_id, display).await?;
    tx.commit(&st.db).await?;
    tracing::info!(user_id = user.id, provider = %done.provider, "cuenta registrada con login externo");
    let mut r = page(&st, &headers, Mode::Pending, "", None)?;
    add_cookie(
        &mut r,
        &set_cookie(EXT_COOKIE, "", 0, st.cfg.secure_cookies(), true),
    )?;
    Ok(r)
}

/// Nombre libre a partir del nombre visible. Nunca el de un desarrollador (lo daría por activo).
async fn free_username(st: &AppState, display: &str) -> AppResult<String> {
    let base = username_from_display(display);
    for n in 0..1000 {
        let candidate = if n == 0 {
            base.clone()
        } else {
            format!("{base}-{n}")
        };
        if !st.cfg.developers.contains(&username_key(&candidate))
            && !users::username_taken(&st.db.read, &candidate).await?
        {
            return Ok(candidate);
        }
    }
    Err(DomainError::UsernameTaken.into())
}

pub async fn logout(State(st): State<AppState>, ctx: Ctx) -> AppResult<Response> {
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    raidmgr_db::audit::record(&mut tx, "user.logout", "app_user", ctx.user.id, None, None).await?;
    tx.commit(&st.db).await?;
    sessions::delete(st.db.write_pool(), &ctx.token).await?;
    let mut r = Redirect::to("/login").into_response();
    r.headers_mut()
        .insert("HX-Redirect", HeaderValue::from_static("/login"));
    add_cookie(
        &mut r,
        &set_cookie(SESSION_COOKIE, "", 0, st.cfg.secure_cookies(), true),
    )?;
    Ok(r)
}
