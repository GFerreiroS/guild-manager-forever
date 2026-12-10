//! Avisos y perfil (idioma, contraseña, cuentas externas vinculadas, exportar y borrar mis datos).

use askama::Template;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderValue, header};
use axum::response::{Html, IntoResponse, Response};
use raidmgr_db::notifications::Notification;
use raidmgr_db::users::Identity;
use raidmgr_db::{notifications, sessions, users};
use raidmgr_domain::account::validate_password;
use raidmgr_domain::permissions::Action;
use raidmgr_domain::{DomainError, LOCALES};
use serde::Deserialize;

use crate::AppState;
use crate::ctx::{Ctx, SESSION_COOKIE};
use crate::error::{AppError, AppResult};
use crate::page::Page;
use crate::util::{redirect, set_cookie};

pub struct NotificationView {
    pub id: i64,
    pub text: String,
    pub link: Option<String>,
    pub created_at: i64,
    pub read: bool,
}

impl NotificationView {
    pub fn new(ctx: &Ctx, host: &raidmgr_plugin_host::Host, n: Notification) -> Self {
        let page = ctx.page("");
        let params: serde_json::Value = serde_json::from_str(&n.params_json).unwrap_or_default();
        let mut args: Vec<(&str, String)> = Vec::new();
        if let Some(obj) = params.as_object() {
            for (k, v) in obj {
                let text = match (k.as_str(), v) {
                    ("starts_at", serde_json::Value::Number(ms)) => {
                        page.dt(&ms.as_i64().unwrap_or_default())
                    }
                    (_, serde_json::Value::String(s)) => s.clone(),
                    (_, other) => other.to_string(),
                };
                args.push((k.as_str(), text));
            }
        }
        // Solo enlaces internos (los avisos de plugins podrían traer cualquier cosa).
        let link = n
            .link
            .filter(|l| l.starts_with('/') && !l.starts_with("//"));
        Self {
            id: n.id,
            // Los de plugins, con sus propios textos (D-75); si no los trae, la clave del core.
            text: host
                .plugin_text(ctx.tr.lang, &n.kind, &args)
                .unwrap_or_else(|| ctx.tr.ta(&n.kind, &args)),
            link,
            created_at: n.created_at,
            read: n.read_at.is_some(),
        }
    }
}

#[derive(Template)]
#[template(path = "notifications.html")]
struct NotificationsPage {
    p: Page,
    items: Vec<NotificationView>,
}

pub async fn notifications(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    let items = notifications::list(&st.db.read, ctx.viewer_id(), 100)
        .await?
        .into_iter()
        .map(|n| NotificationView::new(&ctx, &st.host, n))
        .collect();
    Ok(Html(
        NotificationsPage {
            p: ctx.page("notifications-title").nav("notifications"),
            items,
        }
        .render()?,
    ))
}

#[derive(Deserialize)]
pub struct ReadForm {
    id: Option<i64>,
}

pub async fn mark_read(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<ReadForm>,
) -> AppResult<Response> {
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    notifications::mark_read(&mut tx, ctx.user.id, f.id).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/notifications"))
}

#[derive(Template)]
#[template(path = "profile.html")]
struct ProfilePage {
    p: Page,
    locale: String,
    locales: Vec<&'static str>,
    username: String,
    is_developer: bool,
    has_password: bool,
    email: String,
    /// Cuentas vinculadas, con el nombre del plugin si está cargado.
    accounts: Vec<(Identity, String)>,
    /// Proveedores activos sin vincular: `(id, nombre)`.
    linkable: Vec<(String, String)>,
}

pub async fn profile(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    let providers = st.host.identity_providers();
    let name_of = |id: &str| {
        providers
            .iter()
            .find(|(p, _)| p == id)
            .map_or_else(|| id.to_owned(), |(_, n)| n.clone())
    };
    let accounts: Vec<(Identity, String)> = users::identities(&st.db.read, ctx.user.id)
        .await?
        .into_iter()
        .map(|i| {
            let n = name_of(&i.provider);
            (i, n)
        })
        .collect();
    let linkable = providers
        .iter()
        .filter(|(id, _)| !accounts.iter().any(|(a, _)| a.provider == *id))
        .cloned()
        .collect();
    let page = ProfilePage {
        locale: ctx.user.locale.clone().unwrap_or_default(),
        locales: LOCALES.to_vec(),
        username: ctx.user.display(),
        is_developer: ctx.is_developer,
        has_password: users::password_hash(&st.db.read, ctx.user.id)
            .await?
            .is_some(),
        email: users::email(&st.db.read, ctx.user.id)
            .await?
            .unwrap_or_default(),
        accounts,
        linkable,
        p: ctx.page("profile-title").nav("profile"),
    };
    Ok(Html(page.render()?))
}

#[derive(Deserialize)]
pub struct PasswordForm {
    #[serde(default)]
    current: String,
    password: String,
    password2: String,
}

/// Cambia (o crea, si solo entraba con una cuenta externa) la contraseña. Cierra las demás sesiones.
pub async fn change_password(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<PasswordForm>,
) -> AppResult<Response> {
    let stored = users::password_hash(&st.db.read, ctx.user.id).await?;
    if stored.is_some() && !crate::password::verify(stored, f.current).await? {
        return Err(DomainError::InvalidCredentials.into());
    }
    validate_password(&f.password)?;
    if f.password != f.password2 {
        return Err(DomainError::PasswordMismatch.into());
    }
    let hash = crate::password::hash(f.password).await?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    let keep = sessions::hash(&ctx.token);
    users::set_password(&mut tx, ctx.user.id, &hash, Some(&keep)).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/profile"))
}

#[derive(Deserialize)]
pub struct EmailForm {
    #[serde(default)]
    email: String,
}

/// Pone, cambia o quita (vacío) el correo para recuperar la contraseña.
pub async fn set_email(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<EmailForm>,
) -> AppResult<Response> {
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    users::set_email(&mut tx, ctx.user.id, Some(&f.email)).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/profile"))
}

pub async fn unlink_account(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((editor, name)): Path<(String, String)>,
) -> AppResult<Response> {
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    users::unlink_identity(&mut tx, ctx.user.id, &format!("{editor}/{name}")).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/profile"))
}

#[derive(Deserialize)]
pub struct ProfileForm {
    locale: String,
}

pub async fn save_profile(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<ProfileForm>,
) -> AppResult<Response> {
    let locale = Some(f.locale.trim()).filter(|l| !l.is_empty());
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    users::set_locale(&mut tx, ctx.user.id, locale).await?;
    tx.commit(&st.db).await?;
    let mut r = redirect(&headers, "/profile");
    let c = set_cookie(
        "rm_lang",
        locale.unwrap_or(""),
        st.cfg.session_ttl_days * 86_400,
        st.cfg.secure_cookies(),
        false,
    );
    r.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&c).map_err(|e| AppError::Internal(e.to_string()))?,
    );
    // Recarga completa para que toda la página cambie de idioma.
    r.headers_mut()
        .insert("HX-Refresh", HeaderValue::from_static("true"));
    Ok(r)
}

/// RGPD: todo lo que guardamos del usuario, en JSON.
pub async fn export(State(st): State<AppState>, ctx: Ctx) -> AppResult<Response> {
    ctx.require(Action::ManageOwnData)?;
    let data = users::export(&st.db.read, ctx.viewer_id()).await?;
    let body =
        serde_json::to_string_pretty(&data).map_err(|e| AppError::Internal(e.to_string()))?;
    Ok((
        [
            (header::CONTENT_TYPE, "application/json; charset=utf-8"),
            (
                header::CONTENT_DISPOSITION,
                "attachment; filename=\"raidmgr-mis-datos.json\"",
            ),
        ],
        body,
    )
        .into_response())
}

#[derive(Deserialize)]
pub struct DeleteForm {
    confirm: String,
}

/// RGPD: anonimiza la cuenta (la auditoría se conserva sin datos personales).
pub async fn delete(
    State(st): State<AppState>,
    ctx: Ctx,
    Form(f): Form<DeleteForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManageOwnData)?;
    if f.confirm.trim() != ctx.user.display() {
        return Err(DomainError::InvalidValue {
            field: "confirm",
            value: f.confirm,
        }
        .into());
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    users::anonymize(&mut tx, ctx.user.id).await?;
    tx.commit(&st.db).await?;
    sessions::delete(st.db.write_pool(), &ctx.token).await?;
    let mut r = axum::response::Redirect::to("/login").into_response();
    r.headers_mut()
        .insert("HX-Redirect", HeaderValue::from_static("/login"));
    let c = set_cookie(SESSION_COOKIE, "", 0, st.cfg.secure_cookies(), true);
    r.headers_mut().insert(
        header::SET_COOKIE,
        HeaderValue::from_str(&c).map_err(|e| AppError::Internal(e.to_string()))?,
    );
    Ok(r)
}
