//! Inicio: mis próximas raids, eventos pendientes de responder y avisos.

use askama::Template;
use axum::extract::State;
use axum::response::Html;
use raidmgr_db::events::Event;
use raidmgr_db::{characters, events, lineup, notifications, rosters, signups};

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::Page;
use crate::routes::me::NotificationView;

pub struct Mine {
    pub character_id: i64,
    pub class_id: Option<i64>,
    pub name: String,
    pub status: Option<String>,
    pub convoked: bool,
}

pub struct Row {
    pub event: Event,
    pub mine: Vec<Mine>,
}

/// Un evento con pjs míos de su roster que aún no han respondido: se responde desde el inicio
/// con un toque (un botón por rol posible, y "no puedo").
pub struct Pending {
    pub event: Event,
    pub chars: Vec<PendingChar>,
}

pub struct PendingChar {
    pub character_id: i64,
    pub class_id: Option<i64>,
    pub name: String,
    pub roles: Vec<&'static str>,
}

/// Cuántos eventos sin responder se enseñan abiertos; el resto, plegados.
const PENDING_OPEN: usize = 3;

#[derive(Template)]
#[template(path = "home.html")]
struct HomePage {
    p: Page,
    rows: Vec<Row>,
    pending: Vec<Pending>,
    pending_open: usize,
    notifications: Vec<NotificationView>,
}

pub async fn home(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    ctx.guild()?;
    let uid = ctx.viewer_id();
    let now = raidmgr_db::now_ms();
    let my_chars = characters::claimed_in_guild(&st.db.read, uid).await?;
    let upcoming = events::upcoming_for_user(&st.db.read, uid, now, 20).await?;
    let mut rows = Vec::new();
    let mut pending = Vec::new();
    for e in upcoming {
        let ups = signups::for_event(&st.db.read, e.id).await?;
        let slots = lineup::for_event(&st.db.read, e.id).await?;
        let mut mine = Vec::new();
        let mut to_answer = Vec::new();
        for c in &my_chars {
            let s = ups.iter().find(|s| s.character_id == c.id);
            let convoked =
                e.lineup_published_at.is_some() && slots.iter().any(|l| l.character_id == c.id);
            let membership = rosters::membership(&st.db.read, e.roster_id, c.id).await?;
            let member = membership.is_some();
            if let Some(m) = membership.filter(|_| s.is_none() && e.is_open()) {
                let roles = [
                    (m.can_tank, "tank"),
                    (m.can_heal, "heal"),
                    (m.can_dps, "dps"),
                ]
                .into_iter()
                .filter_map(|(can, r)| can.then_some(r))
                .collect();
                to_answer.push(PendingChar {
                    character_id: c.id,
                    class_id: c.class_id,
                    name: c.name.clone(),
                    roles,
                });
            }
            if member || s.is_some() || convoked {
                mine.push(Mine {
                    character_id: c.id,
                    class_id: c.class_id,
                    name: c.name.clone(),
                    status: s.map(|s| s.status.clone()),
                    convoked,
                });
            }
        }
        if !to_answer.is_empty() {
            pending.push(Pending {
                event: e.clone(),
                chars: to_answer,
            });
        }
        rows.push(Row { event: e, mine });
    }
    let notifications = notifications::list(&st.db.read, uid, 5)
        .await?
        .into_iter()
        .filter(|n| n.read_at.is_none())
        .map(|n| NotificationView::new(&ctx, &st.host, n))
        .collect();
    let page = HomePage {
        p: ctx.page("home-title").nav("home"),
        rows,
        pending,
        pending_open: PENDING_OPEN,
        notifications,
    };
    Ok(Html(page.render()?))
}

#[derive(Template)]
#[template(path = "simple.html")]
pub struct SimplePage {
    pub p: Page,
    pub message: String,
    pub link: Option<(String, String)>,
}

/// La guild aún no está configurada.
pub async fn setup(ctx: Ctx) -> AppResult<Html<String>> {
    let can = ctx.can(raidmgr_domain::permissions::Action::GuildSettings);
    let page = SimplePage {
        message: ctx.tr.t(if can {
            "setup-needed-admin"
        } else {
            "setup-needed"
        }),
        link: can.then(|| ("/admin/guild".to_owned(), ctx.tr.t("setup-go"))),
        p: ctx.page("setup-title"),
    };
    Ok(Html(page.render()?))
}
