//! API JSON versionada para clientes externos (D-62). Hoy se autentica con la misma sesión que
//! la web; el companion de escritorio (F3) traerá su propio mecanismo. Mismos permisos y misma
//! regla de solo lectura en "ver como" (el extractor `Ctx` la aplica).

use axum::extract::{Path, Query, State};
use axum::routing::get;
use axum::{Json, Router};
use raidmgr_db::{characters, events, lineup, now_ms, rosters, signups};
use raidmgr_domain::DomainError;
use raidmgr_domain::permissions::Action;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;

const DAY_MS: i64 = 86_400_000;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/me", get(me))
        .route("/rosters", get(roster_list))
        .route("/rosters/{id}", get(roster_detail))
        .route("/events", get(event_list))
        .route("/events/{id}", get(event_detail))
}

async fn me(State(st): State<AppState>, ctx: Ctx) -> AppResult<Json<Value>> {
    let chars = characters::list_for_user(&st.db.read, ctx.viewer_id()).await?;
    let u = ctx.view_as.as_ref().unwrap_or(&ctx.user);
    Ok(Json(json!({
        "id": u.id,
        "name": u.display(),
        "locale": ctx.tr.lang,
        "guild_role": ctx.p.guild_role.map(raidmgr_domain::GuildRole::as_str),
        "view_as": ctx.view_as.is_some(),
        "characters": chars,
    })))
}

async fn roster_list(State(st): State<AppState>, _ctx: Ctx) -> AppResult<Json<Value>> {
    Ok(Json(
        json!({ "rosters": rosters::list(&st.db.read, false, now_ms()).await? }),
    ))
}

async fn roster_detail(
    State(st): State<AppState>,
    _ctx: Ctx,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let r = rosters::get(&st.db.read, id)
        .await?
        .ok_or(DomainError::NotFound)?;
    let members = rosters::members(&st.db.read, id).await?;
    Ok(Json(json!({ "roster": r, "members": members })))
}

#[derive(Deserialize)]
struct Range {
    from: Option<i64>,
    to: Option<i64>,
    roster: Option<i64>,
}

async fn event_list(
    State(st): State<AppState>,
    _ctx: Ctx,
    Query(q): Query<Range>,
) -> AppResult<Json<Value>> {
    let from = q.from.unwrap_or_else(now_ms);
    // Como mucho 62 días por petición.
    let to = q.to.unwrap_or(from + 14 * DAY_MS).min(from + 62 * DAY_MS);
    Ok(Json(
        json!({ "from": from, "to": to, "events": events::between(&st.db.read, from, to, q.roster).await? }),
    ))
}

async fn event_detail(
    State(st): State<AppState>,
    ctx: Ctx,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let e = events::get(&st.db.read, id)
        .await?
        .ok_or(DomainError::NotFound)?;
    let signups = signups::for_event(&st.db.read, id).await?;
    // La convocatoria sin publicar solo la ve quien la monta.
    let lineup = if e.lineup_published_at.is_some() || ctx.can(Action::ManageLineup(e.roster_id)) {
        Some(lineup::for_event(&st.db.read, id).await?)
    } else {
        None
    };
    Ok(Json(
        json!({ "event": e, "signups": signups, "lineup": lineup }),
    ))
}
