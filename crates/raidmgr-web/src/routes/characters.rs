//! Mis personajes, reclamar, ficha de personaje y buscador.

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{Html, Response};
use axum::{Form, Json};
use raidmgr_db::characters::{self, Character};
use raidmgr_db::instances::LockoutKill;
use raidmgr_db::{instances, rosters};
use raidmgr_domain::permissions::Action;
use raidmgr_domain::{DomainError, Region};
use raidmgr_plugin_host::{PanelView, Slot};
use serde::Deserialize;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::Page;
use crate::util::redirect;

pub struct CharRow {
    pub c: Character,
    pub rosters: Vec<(i64, String, i64, String)>,
}

#[derive(Template)]
#[template(path = "characters.html")]
struct MinePage {
    p: Page,
    chars: Vec<CharRow>,
}

pub async fn mine(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    let mut chars = Vec::new();
    for c in characters::list_for_user(&st.db.read, ctx.viewer_id()).await? {
        let rosters = rosters::active_memberships(&st.db.read, c.id)
            .await?
            .into_iter()
            .map(|(m, role)| (m.roster_id, m.roster_name, i64::from(m.roster_size), role))
            .collect();
        chars.push(CharRow { c, rosters });
    }
    Ok(Html(
        MinePage {
            p: ctx.page("characters-title").nav("characters"),
            chars,
        }
        .render()?,
    ))
}

#[derive(Deserialize)]
pub struct ClaimForm {
    name: String,
    surname: String,
}

pub async fn claim(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<ClaimForm>,
) -> AppResult<Response> {
    ctx.require(Action::ClaimCharacter)?;
    let region: Region = ctx.guild()?.region.parse()?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    characters::request_claim(&mut tx, ctx.user.id, region, &f.name, &f.surname).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/characters"))
}

#[derive(Template)]
#[template(path = "character.html")]
struct CharacterPage {
    p: Page,
    c: Character,
    rosters: Vec<(i64, String, i64, String)>,
    lockouts: Vec<(String, Vec<LockoutKill>)>,
    panels: Vec<PanelView>,
    back: String,
}

pub async fn detail(
    State(st): State<AppState>,
    ctx: Ctx,
    Path(id): Path<i64>,
) -> AppResult<Html<String>> {
    let c = characters::get(&st.db.read, id)
        .await?
        .ok_or(DomainError::NotFound)?;
    let now = raidmgr_db::now_ms();
    let rosters = rosters::active_memberships(&st.db.read, id)
        .await?
        .into_iter()
        .map(|(m, role)| (m.roster_id, m.roster_name, i64::from(m.roster_size), role))
        .collect();
    let mut lockouts = Vec::new();
    for i in instances::list(&st.db.read)
        .await?
        .into_iter()
        .filter(|i| i.active)
    {
        let kills: Vec<LockoutKill> = instances::current_lockouts(&st.db.read, id, i.id, now)
            .await?
            .into_iter()
            .filter(|k| k.instance_id == i.id)
            .collect();
        if !kills.is_empty() {
            lockouts.push((i.name, kills));
        }
    }
    let panels = st
        .host
        .panels(Slot::CharacterPage, id, Some(ctx.viewer_id()), ctx.tr.lang)
        .await;
    let page = CharacterPage {
        p: ctx
            .page("character-title")
            .nav("characters")
            .title_raw(c.display()),
        rosters,
        lockouts,
        panels,
        back: format!("/characters/{id}"),
        c,
    };
    Ok(Html(page.render()?))
}

#[derive(Deserialize)]
pub struct SearchQuery {
    q: String,
}

#[derive(serde::Serialize)]
pub struct SearchResult {
    id: i64,
    name: String,
    class_id: Option<i64>,
}

/// Buscador de pjs de la guild (JSON).
pub async fn search(
    State(st): State<AppState>,
    _ctx: Ctx,
    Query(q): Query<SearchQuery>,
) -> AppResult<Json<Vec<SearchResult>>> {
    if q.q.trim().len() < 2 {
        return Ok(Json(Vec::new()));
    }
    let list = characters::search(&st.db.read, &q.q, true, 20).await?;
    Ok(Json(
        list.into_iter()
            .map(|c| SearchResult {
                id: c.id,
                name: c.display(),
                class_id: c.class_id,
            })
            .collect(),
    ))
}
