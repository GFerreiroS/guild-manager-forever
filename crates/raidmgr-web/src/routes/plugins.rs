//! Plugins: lista, ficha (permisos, configuración, secretos, logs), activar, concesiones,
//! botones de los paneles y webhooks entrantes.

use askama::Template;
use axum::Form;
use axum::body::{Body, Bytes};
use axum::extract::{Path, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use raidmgr_db::plugins::{self, ConfigRow, Grant, LogLine, PluginRow};
use raidmgr_db::rosters::{self, RosterSummary};
use raidmgr_domain::permissions::Action;
use raidmgr_domain::{DomainError, GrantMode};
use raidmgr_plugin_host::{CallError, secrets};
use serde::Deserialize;
use serde_json::Value;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::{AppError, AppResult};
use crate::page::Page;
use crate::util::{checked, non_empty, redirect};

fn plugin_id(editor: &str, name: &str) -> String {
    format!("{editor}/{name}")
}

async fn load(st: &AppState, id: &str) -> AppResult<PluginRow> {
    Ok(plugins::get(&st.db.read, id)
        .await?
        .ok_or(DomainError::NotFound)?)
}

fn strings(v: &Value, path: &[&str]) -> Vec<String> {
    let mut cur = v;
    for p in path {
        match cur.get(p) {
            Some(n) => cur = n,
            None => return Vec::new(),
        }
    }
    cur.as_array().map_or_default(|a| {
        a.iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect()
    })
}

#[derive(Template)]
#[template(path = "plugins.html")]
struct ListPage {
    p: Page,
    plugins: Vec<PluginRow>,
    failing: Vec<String>,
    no_secret_key: bool,
}

pub async fn list(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    ctx.require(Action::ManagePlugins)?;
    Ok(Html(
        ListPage {
            p: ctx.page("plugins-title").nav("admin"),
            plugins: plugins::list(&st.db.read).await?,
            failing: plugins::failing_plugins(&st.db.read).await?,
            no_secret_key: !st.host.has_secret_key(),
        }
        .render()?,
    ))
}

#[derive(Template)]
#[template(path = "plugin.html")]
struct DetailPage {
    p: Page,
    pl: PluginRow,
    name: String,
    description: String,
    read: Vec<String>,
    write: Vec<String>,
    modes: Vec<&'static str>,
    network: Vec<String>,
    events: Vec<String>,
    /// Concesiones con el nombre de su roster (vacío si es global).
    grants: Vec<(Grant, String)>,
    configs: Vec<(ConfigRow, String)>,
    secret_declared: Vec<String>,
    secret_set: Vec<String>,
    logs: Vec<LogLine>,
    rosters: Vec<RosterSummary>,
    jobs: Vec<plugins::JobRun>,
    no_secret_key: bool,
    /// Panel del propio plugin en el hueco `plugin-admin`: el detalle que solo ve el GM.
    panels: Vec<raidmgr_plugin_host::PanelView>,
    back: String,
}

impl DetailPage {
    fn grant_mode(&self, cap: &str) -> String {
        self.grants
            .iter()
            .map(|(g, _)| g)
            .find(|g| g.capability == cap && g.roster_id.is_none())
            .map_or_else(|| "deny".to_owned(), |g| g.mode.clone())
    }
}

fn roster_name(rosters: &[RosterSummary], id: Option<i64>) -> String {
    id.and_then(|i| rosters.iter().find(|r| r.id == i))
        .map_or_default(|r| r.name.clone())
}

pub async fn detail(
    State(st): State<AppState>,
    ctx: Ctx,
    Path((editor, name)): Path<(String, String)>,
) -> AppResult<Html<String>> {
    ctx.require(Action::ManagePlugins)?;
    let id = plugin_id(&editor, &name);
    let pl = load(&st, &id).await?;
    let m: Value = serde_json::from_str(&pl.manifest_json).unwrap_or(Value::Null);
    let rosters = rosters::list(&st.db.read, false, raidmgr_db::now_ms()).await?;
    let page = DetailPage {
        name: m
            .pointer("/plugin/name")
            .and_then(Value::as_str)
            .unwrap_or(&id)
            .to_owned(),
        description: m
            .pointer("/plugin/description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        read: strings(&m, &["permissions", "read"]),
        write: strings(&m, &["permissions", "write"]),
        modes: GrantMode::ALL.iter().map(|m| m.as_str()).collect(),
        network: strings(&m, &["permissions", "network"]),
        events: strings(&m, &["events", "subscribe"]),
        secret_declared: strings(&m, &["secrets", "names"]),
        grants: plugins::grants(&st.db.read, &id)
            .await?
            .into_iter()
            .map(|g| {
                let n = roster_name(&rosters, g.roster_id);
                (g, n)
            })
            .collect(),
        configs: plugins::configs(&st.db.read, &id)
            .await?
            .into_iter()
            .map(|c| {
                let n = roster_name(&rosters, c.roster_id);
                (c, n)
            })
            .collect(),
        secret_set: plugins::secret_names(&st.db.read, &id).await?,
        logs: plugins::logs(&st.db.read, &id, 100).await?,
        jobs: plugins::jobs(&st.db.read, &id).await?,
        no_secret_key: !st.host.has_secret_key(),
        panels: st
            .host
            .panels_for(
                raidmgr_plugin_host::Slot::PluginAdmin,
                0,
                Some(ctx.viewer_id()),
                ctx.tr.lang,
                &|pid| pid == id,
            )
            .await,
        back: format!("/admin/plugins/{id}"),
        rosters,
        p: ctx.page("plugins-title").title_raw(id.clone()).nav("admin"),
        pl,
    };
    Ok(Html(page.render()?))
}

#[derive(Deserialize)]
pub struct EnableForm {
    enabled: Option<String>,
}

pub async fn enable(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((editor, name)): Path<(String, String)>,
    Form(f): Form<EnableForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManagePlugins)?;
    let id = plugin_id(&editor, &name);
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    plugins::set_enabled(&mut tx, &id, checked(f.enabled.as_ref())).await?;
    tx.commit(&st.db).await?;
    st.host.reload(&id).await;
    Ok(redirect(&headers, &format!("/admin/plugins/{id}")))
}

#[derive(Deserialize)]
pub struct GrantForm {
    capability: String,
    roster_id: Option<String>,
    mode: String,
}

pub async fn grant(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((editor, name)): Path<(String, String)>,
    Form(f): Form<GrantForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManagePlugins)?;
    let id = plugin_id(&editor, &name);
    let mode: GrantMode = f.mode.parse()?;
    let roster = non_empty(f.roster_id).and_then(|r| r.parse().ok());
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    plugins::set_grant(&mut tx, &id, &f.capability, roster, mode).await?;
    tx.commit(&st.db).await?;
    st.host.reload(&id).await;
    Ok(redirect(&headers, &format!("/admin/plugins/{id}")))
}

#[derive(Deserialize)]
pub struct ConfigForm {
    roster_id: Option<String>,
    enabled: Option<String>,
    config_json: String,
}

pub async fn config(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((editor, name)): Path<(String, String)>,
    Form(f): Form<ConfigForm>,
) -> AppResult<Response> {
    let roster: Option<i64> = non_empty(f.roster_id).and_then(|r| r.parse().ok());
    match roster {
        Some(r) => ctx.require(Action::ConfigureRosterPlugin(r))?,
        None => ctx.require(Action::ManagePlugins)?,
    }
    let id = plugin_id(&editor, &name);
    let text = if f.config_json.trim().is_empty() {
        "{}"
    } else {
        f.config_json.trim()
    };
    let value: Value = serde_json::from_str(text).map_err(|_| DomainError::InvalidValue {
        field: "config_json",
        value: String::new(),
    })?;
    if !value.is_object() {
        return Err(DomainError::InvalidValue {
            field: "config_json",
            value: String::new(),
        }
        .into());
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    plugins::set_config(&mut tx, &id, roster, checked(f.enabled.as_ref()), &value).await?;
    tx.commit(&st.db).await?;
    st.host.reload(&id).await;
    Ok(redirect(&headers, &format!("/admin/plugins/{id}")))
}

#[derive(Deserialize)]
pub struct SecretForm {
    name: String,
    value: String,
}

pub async fn secret(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((editor, name)): Path<(String, String)>,
    Form(f): Form<SecretForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManagePlugins)?;
    let id = plugin_id(&editor, &name);
    let pl = load(&st, &id).await?;
    let m: Value = serde_json::from_str(&pl.manifest_json).unwrap_or(Value::Null);
    if !strings(&m, &["secrets", "names"]).contains(&f.name) {
        return Err(DomainError::InvalidValue {
            field: "name",
            value: f.name,
        }
        .into());
    }
    let key = st
        .cfg
        .secret_key
        .as_ref()
        .ok_or_else(|| AppError::Internal("falta security.secret_key".into()))?;
    let (nonce, ct) = key
        .seal(&secrets::aad(&id, &f.name), &f.value)
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    plugins::set_secret(&mut tx, &id, &f.name, &nonce, &ct).await?;
    tx.commit(&st.db).await?;
    st.host.reload(&id).await;
    Ok(redirect(&headers, &format!("/admin/plugins/{id}")))
}

#[derive(Deserialize)]
pub struct ActionForm {
    action_id: String,
    payload_json: Option<String>,
    back: Option<String>,
}

/// Clic en un botón de un panel. Lo que haga el plugin pasa por sus concesiones.
pub async fn action(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((editor, name)): Path<(String, String)>,
    Form(f): Form<ActionForm>,
) -> AppResult<Response> {
    let id = plugin_id(&editor, &name);
    if !ctx.p.can_plugin(&id, true) {
        return Err(DomainError::Forbidden.into());
    }
    match st
        .host
        .action(&id, &f.action_id, f.payload_json, Some(ctx.viewer_id()))
        .await
    {
        Ok(()) => {}
        Err(CallError::Unavailable | CallError::Busy) => {
            return Err(DomainError::PluginUnavailable.into());
        }
        Err(CallError::Failed(e)) => {
            tracing::warn!(plugin = %id, error = %e, "acción de plugin fallida");
            return Err(DomainError::PluginFailed.into());
        }
    }
    // Solo se vuelve a rutas propias (evita redirecciones abiertas).
    let back = f
        .back
        .filter(|b| b.starts_with('/') && !b.starts_with("//"))
        .unwrap_or_else(|| "/".to_owned());
    Ok(redirect(&headers, &back))
}

/// Webhook entrante. No usa la sesión: el plugin autentica la petición (p. ej. firma de Discord).
pub async fn hook(
    State(st): State<AppState>,
    Path((editor, name, rest)): Path<(String, String, String)>,
    method: Method,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let id = plugin_id(&editor, &name);
    // Ruta bajo el hook con su query (p. ej. "/callback?code=…&state=…" de un OAuth).
    let path = match uri.query() {
        Some(q) => format!("/{rest}?{q}"),
        None => format!("/{rest}"),
    };
    let hs = headers
        .iter()
        .filter_map(|(k, v)| {
            v.to_str()
                .ok()
                .map(|v| (k.as_str().to_owned(), v.to_owned()))
        })
        .collect();
    match st
        .host
        .hook(&id, method.as_str(), &path, hs, body.to_vec())
        .await
    {
        Ok(r) => {
            let mut resp = Response::new(Body::from(r.body));
            *resp.status_mut() = StatusCode::from_u16(r.status).unwrap_or(StatusCode::BAD_GATEWAY);
            for (k, v) in r.headers {
                if let (Ok(k), Ok(v)) = (HeaderName::try_from(k), HeaderValue::try_from(v)) {
                    resp.headers_mut().append(k, v);
                }
            }
            resp
        }
        Err(CallError::Unavailable) => StatusCode::NOT_FOUND.into_response(),
        Err(CallError::Busy) => StatusCode::SERVICE_UNAVAILABLE.into_response(),
        Err(CallError::Failed(e)) => {
            tracing::warn!(plugin = %id, error = %e, "webhook de plugin fallido");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

#[derive(Deserialize)]
pub struct UninstallForm {
    purge: Option<String>,
}

/// Desinstala un plugin (D-102). Sin reiniciar; sus datos se quedan salvo que se pida borrarlos.
pub async fn uninstall(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((editor, name)): Path<(String, String)>,
    Form(f): Form<UninstallForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManagePlugins)?;
    let id = plugin_id(&editor, &name);
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    plugins::uninstall(&mut tx, &id, checked(f.purge.as_ref())).await?;
    tx.commit(&st.db).await?;
    if let Err(e) = st.host.uninstall(&id).await {
        tracing::warn!(plugin = %id, error = %e, "no se pudo borrar la carpeta del plugin");
    }
    Ok(redirect(&headers, "/admin/plugins"))
}
