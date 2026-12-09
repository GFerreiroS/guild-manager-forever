//! Mis personajes, reclamar, ficha de personaje y buscador.

use askama::Template;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{Html, Response};
use axum::{Form, Json};
use raidmgr_db::characters::{self, Character};
use raidmgr_db::instances::LockoutKill;
use raidmgr_db::{instances, lineup, rosters};
use raidmgr_domain::attendance;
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
    /// `(roster, nombre, tamaño, cargo, % de asistencia)`.
    rosters: Vec<(i64, String, i64, String, Option<i64>)>,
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
    let attendance = lineup::attendance_for_character(
        &st.db.read,
        id,
        now - attendance::DEFAULT_WEEKS * 7 * 86_400_000,
        now,
    )
    .await?;
    let rosters = rosters::active_memberships(&st.db.read, id)
        .await?
        .into_iter()
        .map(|(m, role)| {
            let rate = attendance
                .iter()
                .filter(|_| ctx.can(Action::ViewAttendance(m.roster_id)))
                .find(|(r, _)| *r == m.roster_id)
                .and_then(|(_, n)| n.rate());
            (
                m.roster_id,
                m.roster_name,
                i64::from(m.roster_size),
                role,
                rate,
            )
        })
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
        .panels_for(
            Slot::CharacterPage,
            id,
            Some(ctx.viewer_id()),
            ctx.tr.lang,
            &|id| ctx.p.can_plugin(id, false),
        )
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

/// Color de cada clase de `WoW` para el avatar de reserva (los oficiales, algo oscurecidos para
/// que las iniciales blancas se lean).
fn class_colors(class_id: Option<i64>) -> (&'static str, &'static str) {
    match class_id {
        Some(1) => ("#C69B6D", "#7A5A3A"),
        Some(2) => ("#F48CBA", "#A8466F"),
        Some(3) => ("#AAD372", "#557F2A"),
        Some(4) => ("#E6D14A", "#8A7A12"),
        Some(5) => ("#C9CED6", "#5F6672"),
        Some(6) => ("#E0475F", "#7D1022"),
        Some(7) => ("#2E8CEB", "#0A4C91"),
        Some(8) => ("#3FC7EB", "#13708A"),
        Some(9) => ("#8788EE", "#4446A8"),
        Some(11) => ("#FF7C0A", "#A04A00"),
        _ => ("#8E8E93", "#48484A"),
    }
}

/// Avatar de reserva: iniciales sobre el color de la clase. Solo letras (los nombres ya se
/// validan), pero se escapan igual.
fn fallback_svg(c: &Character, kind: raidmgr_domain::PortraitKind) -> String {
    let (light, dark) = class_colors(c.class_id);
    // El banner (`inset`) lleva encima el nombre: solo el degradado. El avatar, las iniciales.
    let (w, h, text) = match kind {
        raidmgr_domain::PortraitKind::Avatar => {
            let initials: String = [&c.name, &c.surname]
                .iter()
                .filter_map(|s| s.chars().next())
                .flat_map(char::to_uppercase)
                .filter(|ch| ch.is_alphabetic())
                .collect();
            let text = format!(
                r##"<text x="50%" y="50%" dy=".35em" text-anchor="middle" font-family="-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif" font-size="34" font-weight="600" fill="#fff" fill-opacity=".95">{initials}</text>"##
            );
            (84, 84, text)
        }
        raidmgr_domain::PortraitKind::Inset => (230, 116, String::new()),
    };
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="0 0 {w} {h}"><defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="{light}"/><stop offset="1" stop-color="{dark}"/></linearGradient></defs><rect width="{w}" height="{h}" fill="url(#g)"/>{text}</svg>"#
    )
}

/// Imagen de un personaje (`avatar` o `inset`). Si el plugin aún no la trajo, un avatar con las
/// iniciales y el color de la clase. Con `ETag`: las listas piden muchas y casi nunca cambian.
pub async fn portrait(
    State(st): State<AppState>,
    _ctx: Ctx,
    headers: HeaderMap,
    Path((id, kind)): Path<(i64, String)>,
) -> AppResult<Response> {
    use axum::http::{HeaderValue, StatusCode, header};
    use axum::response::IntoResponse;
    use sha2::{Digest, Sha256};

    let kind: raidmgr_domain::PortraitKind = kind.parse().map_err(|_| DomainError::NotFound)?;
    // La de reserva se revalida siempre, para que la real aparezca en cuanto llegue.
    let (mime, body, tag, cache) =
        if let Some(p) = characters::portrait(&st.db.read, id, kind).await? {
            (p.mime, p.data, p.sha256, "private, max-age=600")
        } else {
            let c = characters::get(&st.db.read, id)
                .await?
                .ok_or(DomainError::NotFound)?;
            let svg = fallback_svg(&c, kind).into_bytes();
            let tag = hex::encode(&Sha256::digest(&svg)[..12]);
            ("image/svg+xml".to_owned(), svg, tag, "private, no-cache")
        };
    let etag = format!("\"{}\"", &tag[..tag.len().min(24)]);
    let cache = HeaderValue::from_static(cache);
    let etag_value = HeaderValue::from_str(&etag).map_err(|_| DomainError::NotFound)?;
    if headers
        .get(header::IF_NONE_MATCH)
        .is_some_and(|v| v.as_bytes() == etag.as_bytes())
    {
        return Ok((
            StatusCode::NOT_MODIFIED,
            [(header::ETAG, etag_value), (header::CACHE_CONTROL, cache)],
        )
            .into_response());
    }
    let mime = HeaderValue::from_str(&mime).map_err(|_| DomainError::NotFound)?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (header::ETAG, etag_value),
            (header::CACHE_CONTROL, cache),
        ],
        body,
    )
        .into_response())
}
