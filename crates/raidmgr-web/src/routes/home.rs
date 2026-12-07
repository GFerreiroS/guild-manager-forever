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
    pub name: String,
    pub status: Option<String>,
    pub convoked: bool,
}

pub struct Row {
    pub event: Event,
    pub mine: Vec<Mine>,
}

#[derive(Template)]
#[template(path = "home.html")]
struct HomePage {
    p: Page,
    rows: Vec<Row>,
    pending: Vec<Event>,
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
        let mut needs_answer = false;
        for c in &my_chars {
            let s = ups.iter().find(|s| s.character_id == c.id);
            let convoked =
                e.lineup_published_at.is_some() && slots.iter().any(|l| l.character_id == c.id);
            let member = rosters::membership(&st.db.read, e.roster_id, c.id)
                .await?
                .is_some();
            if member && s.is_none() && e.is_open() {
                needs_answer = true;
            }
            if member || s.is_some() || convoked {
                mine.push(Mine {
                    name: c.name.clone(),
                    status: s.map(|s| s.status.clone()),
                    convoked,
                });
            }
        }
        if needs_answer {
            pending.push(e.clone());
        }
        rows.push(Row { event: e, mine });
    }
    let notifications = notifications::list(&st.db.read, uid, 5)
        .await?
        .into_iter()
        .filter(|n| n.read_at.is_none())
        .map(|n| NotificationView::new(&ctx, n))
        .collect();
    let page = HomePage {
        p: ctx.page("home-title").nav("home"),
        rows,
        pending,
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
