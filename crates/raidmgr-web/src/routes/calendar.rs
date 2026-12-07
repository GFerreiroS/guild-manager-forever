//! Calendario: semana actual y siguiente, por día, con todos los rosters.

use askama::Template;
use axum::extract::{Query, State};
use axum::response::Html;
use jiff::ToSpan;
use raidmgr_db::events::Event;
use raidmgr_db::{characters, events, rosters, signups};
use raidmgr_domain::schedule;
use serde::Deserialize;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::Page;

pub struct CalEvent {
    pub event: Event,
    pub tanks: i64,
    pub heals: i64,
    pub dps: i64,
}

pub struct Day {
    pub label: String,
    pub today: bool,
    pub events: Vec<CalEvent>,
}

#[derive(Template)]
#[template(path = "calendar.html")]
struct CalendarPage {
    p: Page,
    days: Vec<Day>,
    week: i64,
    roster: Option<i64>,
    mine: bool,
    rosters: Vec<(i64, String)>,
}

#[derive(Deserialize)]
pub struct CalQuery {
    #[serde(default)]
    week: i64,
    roster: Option<String>,
    mine: Option<String>,
}

pub async fn calendar(
    State(st): State<AppState>,
    ctx: Ctx,
    Query(q): Query<CalQuery>,
) -> AppResult<Html<String>> {
    ctx.guild()?;
    let now = raidmgr_db::now_ms();
    let today = schedule::local_date(now, &ctx.tz)?;
    let monday = today
        .checked_sub(i64::from(schedule::iso_weekday(today) - 1).days())
        .and_then(|d| d.checked_add((q.week.clamp(-52, 52) * 7).days()))
        .map_err(|_| raidmgr_domain::DomainError::InvalidDateTime)?;
    let start = schedule::local_to_utc(monday, jiff::civil::Time::midnight(), &ctx.tz)?;
    let end_date = monday
        .checked_add(14.days())
        .map_err(|_| raidmgr_domain::DomainError::InvalidDateTime)?;
    let end = schedule::local_to_utc(end_date, jiff::civil::Time::midnight(), &ctx.tz)?;
    let roster = q.roster.as_deref().and_then(|r| r.parse().ok());
    let mine = crate::util::checked(q.mine.as_ref());
    let mut list = events::between(&st.db.read, start, end, roster).await?;
    if mine {
        let mut my_rosters = Vec::new();
        for c in characters::claimed_in_guild(&st.db.read, ctx.viewer_id()).await? {
            for (m, _) in rosters::active_memberships(&st.db.read, c.id).await? {
                my_rosters.push(m.roster_id);
            }
        }
        list.retain(|e| my_rosters.contains(&e.roster_id));
    }
    let counts = signups::role_counts(&st.db.read, start, end).await?;
    let page = ctx.page("calendar-title").nav("calendar");
    let mut days = Vec::new();
    for i in 0..14 {
        let date = monday
            .checked_add(i.days())
            .map_err(|_| raidmgr_domain::DomainError::InvalidDateTime)?;
        let day_start = schedule::local_to_utc(date, jiff::civil::Time::midnight(), &ctx.tz)?;
        let events = list
            .iter()
            .filter(|e| schedule::local_date(e.starts_at, &ctx.tz).is_ok_and(|d| d == date))
            .map(|e| {
                let n = |role: &str| {
                    counts
                        .iter()
                        .find(|(id, r, _)| *id == e.id && r == role)
                        .map_or(0, |c| c.2)
                };
                CalEvent {
                    tanks: n("tank"),
                    heals: n("heal"),
                    dps: n("dps"),
                    event: e.clone(),
                }
            })
            .collect();
        days.push(Day {
            label: page.date(&day_start),
            today: date == today,
            events,
        });
    }
    let rosters = rosters::list(&st.db.read, false, now)
        .await?
        .into_iter()
        .map(|r| (r.id, r.name))
        .collect();
    Ok(Html(
        CalendarPage {
            p: page,
            days,
            week: q.week,
            roster,
            mine,
            rosters,
        }
        .render()?,
    ))
}
