//! Bandeja de propuestas de plugins (Q4: las de un roster las deciden su RL y oficiales, y los
//! oficiales de guild y el GM; las globales, oficiales de guild y GM).

use askama::Template;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{Html, Response};
use raidmgr_db::plugins::{self, Proposal};
use raidmgr_domain::DomainError;
use raidmgr_domain::permissions::Action;
use serde::Deserialize;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::Page;
use crate::util::redirect;

fn can_decide(ctx: &Ctx, p: &Proposal) -> bool {
    match p.scope_roster_id {
        Some(r) => ctx.can(Action::DecideRosterProposal(r)),
        None => ctx.can(Action::DecideGlobalProposal),
    }
}

/// Puede abrir la bandeja: decide globales o es RL/oficial de algún roster.
pub fn can_open_inbox(ctx: &Ctx) -> bool {
    ctx.can(Action::DecideGlobalProposal)
        || ctx
            .p
            .roster_roles
            .keys()
            .any(|r| ctx.can(Action::DecideRosterProposal(*r)))
}

#[derive(Template)]
#[template(path = "proposals.html")]
struct ProposalsPage {
    p: Page,
    pending: Vec<Proposal>,
    decided: Vec<Proposal>,
}

pub async fn list(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    if !can_open_inbox(&ctx) {
        return Err(DomainError::Forbidden.into());
    }
    let mut pending = Vec::new();
    let mut decided = Vec::new();
    for p in plugins::proposals(&st.db.read, false, 200).await? {
        if !can_decide(&ctx, &p) {
            continue;
        }
        if p.status == "pending" {
            pending.push(p);
        } else if decided.len() < 50 {
            decided.push(p);
        }
    }
    Ok(Html(
        ProposalsPage {
            p: ctx.page("proposals-title").nav("proposals"),
            pending,
            decided,
        }
        .render()?,
    ))
}

#[derive(Deserialize)]
pub struct DecideForm {
    approve: String,
}

pub async fn decide(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<DecideForm>,
) -> AppResult<Response> {
    let p = plugins::get_proposal(&st.db.read, id)
        .await?
        .ok_or(DomainError::NotFound)?;
    if !can_decide(&ctx, &p) {
        return Err(DomainError::Forbidden.into());
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    raidmgr_plugin_host::decide_proposal(&mut tx, &st.db.read, id, f.approve == "1").await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/proposals"))
}
