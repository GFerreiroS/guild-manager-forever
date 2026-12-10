//! Marketplace de plugins (D-100, D-101): catálogos en repositorios git. El GM los añade,
//! los actualiza (lo único en que el core habla con git) e instala o actualiza plugins sin
//! reiniciar. Lo que se instala empieza desactivado y sin escrituras.

use std::collections::BTreeSet;

use askama::Template;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{Html, Response};
use raidmgr_db::marketplaces::{self, Marketplace};
use raidmgr_db::plugins;
use raidmgr_domain::DomainError;
use raidmgr_domain::permissions::Action;
use raidmgr_plugin_host::{CatalogEntry, MarketError};
use serde::Deserialize;
use serde_json::Value;
use tracing::warn;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::Page;
use crate::util::redirect;

const BACK: &str = "/admin/marketplace";

/// Un plugin del catálogo, con lo que hay instalado.
struct EntryView {
    folder: String,
    id: String,
    name: String,
    version: String,
    description: String,
    /// "install" | "installed" | "update"
    state: &'static str,
    installed_version: String,
    /// Permisos que pide y la versión instalada no tenía (empezarán denegados).
    new_caps: Vec<String>,
}

struct MarketView {
    m: Marketplace,
    title: String,
    downloaded: bool,
    entries: Vec<EntryView>,
    broken: Vec<(String, String)>,
}

#[derive(Template)]
#[template(path = "admin_marketplace.html")]
struct MarketPage {
    p: Page,
    markets: Vec<MarketView>,
}

fn caps(read: &[String], write: &[String]) -> Vec<String> {
    read.iter()
        .map(|c| format!("read:{c}"))
        .chain(write.iter().map(|c| format!("write:{c}")))
        .collect()
}

fn installed_caps(manifest_json: &str) -> BTreeSet<String> {
    let m: Value = serde_json::from_str(manifest_json).unwrap_or(Value::Null);
    let list = |kind: &str| -> Vec<String> {
        m.pointer(&format!("/permissions/{kind}"))
            .and_then(Value::as_array)
            .map_or_default(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
    };
    caps(&list("read"), &list("write")).into_iter().collect()
}

fn entry_view(e: &CatalogEntry, installed: &[plugins::PluginRow]) -> EntryView {
    let pm = &e.manifest.plugin;
    let wanted = caps(&e.manifest.permissions.read, &e.manifest.permissions.write);
    let (state, installed_version, new_caps) = match installed.iter().find(|p| p.id == pm.id) {
        None => ("install", String::new(), Vec::new()),
        Some(p) if p.version == pm.version && p.wasm_sha256 == e.sha256 => {
            ("installed", p.version.clone(), Vec::new())
        }
        Some(p) => {
            let have = installed_caps(&p.manifest_json);
            let new = wanted.into_iter().filter(|c| !have.contains(c)).collect();
            ("update", p.version.clone(), new)
        }
    };
    EntryView {
        folder: e.folder.clone(),
        id: pm.id.clone(),
        name: pm.name.clone(),
        version: pm.version.clone(),
        description: pm.description.clone(),
        state,
        installed_version,
        new_caps,
    }
}

pub async fn page(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    ctx.require(Action::ManagePlugins)?;
    let installed = plugins::list(&st.db.read).await?;
    let mut markets = Vec::new();
    for m in marketplaces::list(&st.db.read).await? {
        let catalog = st.host.catalog(m.id).unwrap_or_else(|e| {
            warn!(marketplace = m.id, error = %e, "catálogo ilegible");
            None
        });
        let downloaded = catalog.is_some();
        let catalog = catalog.unwrap_or_default();
        markets.push(MarketView {
            title: m.name.clone().unwrap_or_else(|| m.url.clone()),
            downloaded,
            entries: catalog
                .entries
                .iter()
                .map(|e| entry_view(e, &installed))
                .collect(),
            broken: catalog.broken,
            m,
        });
    }
    Ok(Html(
        MarketPage {
            p: ctx.page("market-title").nav("admin"),
            markets,
        }
        .render()?,
    ))
}

/// Descarga el catálogo y guarda el resultado (nombre o error) para enseñarlo.
async fn fetch_and_record(st: &AppState, ctx: &Ctx, m_id: i64, url: &str) -> AppResult<()> {
    let res = st.host.fetch_marketplace(m_id, url).await;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    match &res {
        Ok(cat) => {
            marketplaces::set_fetched(
                &mut tx,
                m_id,
                cat.name.as_deref(),
                cat.description.as_deref(),
                None,
            )
            .await?;
        }
        Err(e) => {
            warn!(marketplace = m_id, error = %e, "no se pudo descargar el marketplace");
            let msg = e.to_string();
            marketplaces::set_fetched(&mut tx, m_id, None, None, Some(&msg)).await?;
        }
    }
    tx.commit(&st.db).await?;
    Ok(())
}

#[derive(Deserialize)]
pub struct AddForm {
    url: String,
}

pub async fn add(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<AddForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManagePlugins)?;
    let url = f.url.trim();
    if !st.host.marketplace_url_ok(url) {
        return Err(DomainError::MarketplaceUrl.into());
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    let id = marketplaces::add(&mut tx, url).await?;
    tx.commit(&st.db).await?;
    fetch_and_record(&st, &ctx, id, url).await?;
    Ok(redirect(&headers, BACK))
}

async fn load(st: &AppState, id: i64) -> AppResult<Marketplace> {
    Ok(marketplaces::get(&st.db.read, id)
        .await?
        .ok_or(DomainError::NotFound)?)
}

pub async fn refresh(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    ctx.require(Action::ManagePlugins)?;
    let m = load(&st, id).await?;
    fetch_and_record(&st, &ctx, m.id, &m.url).await?;
    Ok(redirect(&headers, BACK))
}

pub async fn remove(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    ctx.require(Action::ManagePlugins)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    marketplaces::remove(&mut tx, id).await?;
    tx.commit(&st.db).await?;
    if let Err(e) = st.host.forget_marketplace(id) {
        warn!(marketplace = id, error = %e, "no se pudo borrar la copia local");
    }
    Ok(redirect(&headers, BACK))
}

#[derive(Deserialize)]
pub struct InstallForm {
    folder: String,
}

pub async fn install(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<InstallForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManagePlugins)?;
    load(&st, id).await?;
    let plugin = st.host.install(id, &f.folder).await.map_err(|e| {
        warn!(marketplace = id, folder = %f.folder, error = %e, "no se pudo instalar");
        match e {
            MarketError::NotInCatalog => DomainError::NotFound,
            _ => DomainError::PluginInstallFailed,
        }
    })?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    plugins::mark_marketplace(&mut tx, &plugin).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/admin/plugins/{plugin}")))
}
