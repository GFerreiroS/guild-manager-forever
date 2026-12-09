//! Evento: sign-ups, voluntarios, convocatoria (arrastrar y soltar con alternativa de botones),
//! préstamos, asistencia y publicación. El tiempo real va por `/live` (ver `live.rs`).

use askama::Template;
use axum::Form;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use axum::response::{Html, Response};
use raidmgr_db::characters::Character;
use raidmgr_db::events::Event;
use raidmgr_db::instances::Instance;
use raidmgr_db::lineup::LineupSlot;
use raidmgr_db::rosters::Member;
use raidmgr_db::signups::Signup;
use raidmgr_db::{characters, events, instances, lineup, rosters, signups};
use raidmgr_domain::permissions::Action;
use raidmgr_domain::signup::SignupInput;
use raidmgr_domain::{Attendance, DomainError, Region, Role, SignupStatus};
use raidmgr_plugin_host::{Component, PanelView, Slot};
use serde::Deserialize;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::Page;
use crate::routes::rosters::EventForm;
use crate::util::{non_empty, redirect};

/// Un pj mío y lo que puede responder.
pub struct MyChar {
    pub c: Character,
    pub member: bool,
    pub roles: Vec<&'static str>,
    pub current: Option<Signup>,
}

/// Candidato a la convocatoria (no está en ella).
pub struct Candidate {
    pub character_id: i64,
    pub name: String,
    pub class_id: Option<i64>,
    pub status: Option<String>,
    pub role: Option<String>,
    pub comment: Option<String>,
    pub volunteer: bool,
    pub locked: bool,
}

pub struct SlotView {
    pub s: LineupSlot,
    pub locked: bool,
    pub badges: Vec<(String, &'static str)>,
    pub can_answer: bool,
}

/// Parte que se refresca sola (SSE).
pub struct Live {
    pub event: Event,
    pub groups: Vec<(String, Vec<Signup>)>,
    pub volunteers: Vec<Signup>,
    pub slots: Vec<SlotView>,
    pub candidates: Vec<Candidate>,
    pub warnings: Vec<String>,
    pub count: usize,
    pub can_lineup: bool,
    pub can_attendance: bool,
    pub show_lineup: bool,
    pub started: bool,
    pub loan_options: Vec<(String, bool)>,
}

impl Live {
    pub fn by_role(&self, role: &str) -> Vec<&SlotView> {
        self.slots.iter().filter(|s| s.s.role == role).collect()
    }

    /// La convocatoria tiene tantos pjs como plazas el roster.
    pub fn full(&self) -> bool {
        i64::try_from(self.count).unwrap_or(i64::MAX) >= self.event.roster_size
    }

    /// Mínimo del roster para un rol (los DPS no tienen).
    pub fn min_for(&self, role: &str) -> Option<i64> {
        match role {
            "tank" => Some(self.event.min_tanks),
            "heal" => Some(self.event.min_heals),
            _ => None,
        }
    }

    /// No llega al mínimo de tanques o sanadores del roster.
    pub fn short(&self, role: &str) -> bool {
        let n = i64::try_from(self.by_role(role).len()).unwrap_or(i64::MAX);
        match role {
            "tank" => n < self.event.min_tanks,
            "heal" => n < self.event.min_heals,
            _ => false,
        }
    }
}

#[derive(Template)]
#[template(path = "event.html")]
struct EventPage {
    p: Page,
    live: Live,
    mine: Vec<MyChar>,
    instances: Vec<Instance>,
    can_edit: bool,
    panels: Vec<PanelView>,
    statuses: Vec<&'static str>,
}

impl EventPage {
    fn back(&self) -> String {
        format!("/events/{}", self.live.event.id)
    }
}

#[derive(Template)]
#[template(path = "event_live.html")]
struct LiveFragment {
    p: Page,
    live: Live,
}

async fn load_event(st: &AppState, id: i64) -> AppResult<Event> {
    Ok(events::get(&st.db.read, id)
        .await?
        .ok_or(DomainError::NotFound)?)
}

async fn load_live(st: &AppState, ctx: &Ctx, event: Event) -> AppResult<Live> {
    let now = raidmgr_db::now_ms();
    let id = event.id;
    let can_lineup = ctx.can(Action::ManageLineup(event.roster_id));
    let can_attendance = ctx.can(Action::MarkAttendance(event.roster_id));
    let all = signups::for_event(&st.db.read, id).await?;
    let slots = lineup::for_event(&st.db.read, id).await?;
    let locked = lineup::locked_for_event(&st.db.read, &event, now).await?;
    let members: Vec<Member> = rosters::members(&st.db.read, event.roster_id).await?;
    let (volunteers, member_signups): (Vec<Signup>, Vec<Signup>) =
        all.into_iter().partition(|s| s.kind == "volunteer");
    let mut groups = Vec::new();
    for status in ["yes", "late", "tentative", "bench", "no"] {
        let list: Vec<Signup> = member_signups
            .iter()
            .filter(|s| s.status == status)
            .cloned()
            .collect();
        if !list.is_empty() {
            groups.push((status.to_owned(), list));
        }
    }
    let warnings = lineup::warnings(&st.db.read, &event)
        .await?
        .into_iter()
        .map(|w| {
            let name = |cid: i64| {
                slots
                    .iter()
                    .find(|s| s.character_id == cid)
                    .map_or_default(LineupSlot::display)
            };
            match w {
                raidmgr_domain::lineup::Warning::MissingTanks { have, need }
                | raidmgr_domain::lineup::Warning::MissingHeals { have, need } => ctx.tr.ta(
                    w.fluent_key(),
                    &[("have", have.to_string()), ("need", need.to_string())],
                ),
                raidmgr_domain::lineup::Warning::LoanPending { character_id }
                | raidmgr_domain::lineup::Warning::LoanDeclined { character_id } => {
                    ctx.tr.t1(w.fluent_key(), "name", &name(character_id))
                }
            }
        })
        .collect();
    let viewer = ctx.viewer_id();
    let mut slot_views = Vec::new();
    for s in slots.iter().cloned() {
        let mut badges: Vec<(String, &'static str)> = Vec::new();
        for panel in st
            .host
            .panels_for(
                Slot::LineupRow,
                s.character_id,
                Some(viewer),
                ctx.tr.lang,
                &|id| ctx.p.can_plugin(id, false),
            )
            .await
        {
            for c in panel.components {
                if let Component::Badge { label, level } = c {
                    badges.push((label, level.css()));
                }
            }
        }
        let pending = s.loan_status.as_deref() == Some("pending");
        let owner = s.user_id == Some(viewer) && s.claim_status == "approved";
        let can_answer = pending && (owner || (s.claim_status != "approved" && can_lineup));
        slot_views.push(SlotView {
            locked: locked.contains(&s.character_id),
            badges,
            can_answer,
            s,
        });
    }
    let in_lineup = |cid: i64| slots.iter().any(|s| s.character_id == cid);
    let mut candidates: Vec<Candidate> = Vec::new();
    if can_lineup {
        for s in member_signups
            .iter()
            .chain(volunteers.iter())
            .filter(|s| s.status != "no" && !in_lineup(s.character_id))
        {
            candidates.push(Candidate {
                character_id: s.character_id,
                name: s.display(),
                class_id: s.class_id,
                status: Some(s.status.clone()),
                role: s.role.clone(),
                comment: s.comment.clone(),
                volunteer: s.kind == "volunteer",
                locked: locked.contains(&s.character_id),
            });
        }
        // Miembros sin respuesta (pueden estar sin reclamar: los oficiales montan grupos igual).
        for m in members.iter().filter(|m| {
            !in_lineup(m.character_id)
                && !member_signups
                    .iter()
                    .any(|s| s.character_id == m.character_id)
        }) {
            let role = if m.can_tank {
                "tank"
            } else if m.can_heal {
                "heal"
            } else {
                "dps"
            };
            candidates.push(Candidate {
                character_id: m.character_id,
                name: m.display(),
                class_id: m.class_id,
                status: None,
                role: Some(role.to_owned()),
                comment: None,
                volunteer: false,
                locked: locked.contains(&m.character_id),
            });
        }
    }
    // Préstamos: pjs de la guild que no son del roster.
    let loan_options = if can_lineup && event.instance_id.is_some() && event.is_open() {
        let mut out = Vec::new();
        let mut after = 0;
        loop {
            let batch = characters::list(&st.db.read, after, 500).await?;
            let Some(last) = batch.last() else { break };
            after = last.id;
            for c in batch.into_iter().filter(|c| {
                c.in_guild && !in_lineup(c.id) && !members.iter().any(|m| m.character_id == c.id)
            }) {
                out.push((c.display(), locked.contains(&c.id)));
            }
        }
        out
    } else {
        Vec::new()
    };
    let count = raidmgr_domain::lineup::occupied(
        &slots
            .iter()
            .filter_map(LineupSlot::rule_slot)
            .collect::<Vec<_>>(),
    );
    Ok(Live {
        show_lineup: can_lineup || event.lineup_published_at.is_some(),
        started: now >= event.starts_at,
        groups,
        volunteers,
        slots: slot_views,
        candidates,
        warnings,
        count,
        can_lineup: can_lineup && event.is_open(),
        can_attendance: can_attendance && event.status != "cancelled",
        loan_options,
        event,
    })
}

pub async fn detail(
    State(st): State<AppState>,
    ctx: Ctx,
    Path(id): Path<i64>,
) -> AppResult<Html<String>> {
    let event = load_event(&st, id).await?;
    let viewer = ctx.viewer_id();
    let mut mine = Vec::new();
    let all = signups::for_event(&st.db.read, id).await?;
    for c in characters::claimed_in_guild(&st.db.read, viewer).await? {
        let m = rosters::membership(&st.db.read, event.roster_id, c.id).await?;
        let roles = match &m {
            Some(m) => m.roles().roles().into_iter().map(Role::as_str).collect(),
            None => vec!["tank", "heal", "dps"],
        };
        let current = all.iter().find(|s| s.character_id == c.id).cloned();
        mine.push(MyChar {
            member: m.is_some(),
            roles,
            current,
            c,
        });
    }
    let has_leader = rosters::has_leader(&st.db.read, event.roster_id).await?;
    let can_edit = event.is_open()
        && ctx.can(Action::ManageSchedule {
            roster_id: event.roster_id,
            has_leader,
        });
    let panels = st
        .host
        .panels_for(Slot::EventPage, id, Some(viewer), ctx.tr.lang, &|id| {
            ctx.p.can_plugin(id, false)
        })
        .await;
    let title = format!(
        "{} · {}",
        event.roster_name,
        ctx.page("").dt(&event.starts_at)
    );
    let live = load_live(&st, &ctx, event).await?;
    let page = EventPage {
        p: ctx.page("event-title").nav("calendar").title_raw(title),
        live,
        mine,
        instances: instances::list(&st.db.read)
            .await?
            .into_iter()
            .filter(|i| i.active)
            .collect(),
        can_edit,
        panels,
        statuses: SignupStatus::ALL.iter().map(|s| s.as_str()).collect(),
    };
    Ok(Html(page.render()?))
}

/// Fragmento que se vuelve a pedir cuando llega un aviso por SSE.
pub async fn live(
    State(st): State<AppState>,
    ctx: Ctx,
    Path(id): Path<i64>,
) -> AppResult<Html<String>> {
    let event = load_event(&st, id).await?;
    let live = load_live(&st, &ctx, event).await?;
    Ok(Html(
        LiveFragment {
            p: ctx.page(""),
            live,
        }
        .render()?,
    ))
}

async fn require_schedule(st: &AppState, ctx: &Ctx, event: &Event) -> AppResult<()> {
    let has_leader = rosters::has_leader(&st.db.read, event.roster_id).await?;
    ctx.require(Action::ManageSchedule {
        roster_id: event.roster_id,
        has_leader,
    })
}

pub async fn edit(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<EventForm>,
) -> AppResult<Response> {
    let event = load_event(&st, id).await?;
    require_schedule(&st, &ctx, &event).await?;
    let input = f.input(&ctx)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    events::update_event(&mut tx, id, input).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{id}")))
}

pub async fn cancel(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    let event = load_event(&st, id).await?;
    require_schedule(&st, &ctx, &event).await?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    events::cancel_event(&mut tx, id).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{id}")))
}

#[derive(Deserialize)]
pub struct SignupForm {
    character_id: i64,
    status: String,
    role: Option<String>,
    comment: Option<String>,
    /// A dónde volver (el inicio responde sin abrir el evento). Solo rutas locales.
    back: Option<String>,
}

pub async fn signup(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<SignupForm>,
) -> AppResult<Response> {
    ctx.require(Action::SignUp)?;
    let status: SignupStatus = f.status.parse()?;
    let role = non_empty(f.role).map(|r| r.parse::<Role>()).transpose()?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    signups::set(
        &mut tx,
        ctx.user.id,
        id,
        f.character_id,
        SignupInput {
            status,
            role,
            comment: f.comment,
        },
    )
    .await?;
    tx.commit(&st.db).await?;
    let back = f
        .back
        .filter(|b| b.starts_with('/') && !b.starts_with("//") && !b.contains('\\'))
        .unwrap_or_else(|| format!("/events/{id}"));
    Ok(redirect(&headers, &back))
}

#[derive(Deserialize)]
pub struct LineupForm {
    character_id: Option<i64>,
    /// "Nombre Apellido" (buscador de préstamos).
    character: Option<String>,
    role: String,
}

async fn require_lineup(st: &AppState, ctx: &Ctx, id: i64) -> AppResult<Event> {
    let event = load_event(st, id).await?;
    ctx.require(Action::ManageLineup(event.roster_id))?;
    Ok(event)
}

pub async fn lineup_add(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<LineupForm>,
) -> AppResult<Response> {
    require_lineup(&st, &ctx, id).await?;
    let role: Role = f.role.parse()?;
    let cid = match (f.character_id, non_empty(f.character)) {
        (Some(c), _) => c,
        (None, Some(text)) => {
            let region: Region = ctx.guild()?.region.parse()?;
            let mut parts = text.split_whitespace();
            let (Some(n), Some(s)) = (parts.next(), parts.next()) else {
                return Err(DomainError::InvalidValue {
                    field: "character",
                    value: text,
                }
                .into());
            };
            characters::find(&st.db.read, region.as_str(), n, s)
                .await?
                .ok_or(DomainError::NotFound)?
                .id
        }
        (None, None) => return Err(DomainError::Required("character").into()),
    };
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    lineup::add(&mut tx, id, cid, role).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{id}")))
}

pub async fn lineup_remove(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((id, cid)): Path<(i64, i64)>,
) -> AppResult<Response> {
    require_lineup(&st, &ctx, id).await?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    lineup::remove(&mut tx, id, cid).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{id}")))
}

#[derive(Deserialize)]
pub struct RoleForm {
    role: String,
}

pub async fn lineup_role(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((id, cid)): Path<(i64, i64)>,
    Form(f): Form<RoleForm>,
) -> AppResult<Response> {
    require_lineup(&st, &ctx, id).await?;
    let role: Role = f.role.parse()?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    lineup::set_role(&mut tx, id, cid, role).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{id}")))
}

pub async fn publish(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    require_lineup(&st, &ctx, id).await?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    // Los mínimos sin cubrir solo avisan (Q1): el RL puede tener motivos.
    lineup::publish(&mut tx, id).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{id}")))
}

#[derive(Deserialize)]
pub struct LoanForm {
    accept: String,
}

pub async fn loan_answer(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((id, cid)): Path<(i64, i64)>,
    Form(f): Form<LoanForm>,
) -> AppResult<Response> {
    let event = load_event(&st, id).await?;
    let c = characters::get(&st.db.read, cid)
        .await?
        .ok_or(DomainError::NotFound)?;
    // Responde el dueño del pj; si el pj no está reclamado, quien convoca.
    let owner = c.is_claimed() && c.user_id == Some(ctx.user.id);
    if !owner && (c.is_claimed() || !ctx.can(Action::ManageLineup(event.roster_id))) {
        return Err(DomainError::Forbidden.into());
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    lineup::answer_loan(&mut tx, id, cid, f.accept == "1").await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{id}")))
}

#[derive(Deserialize)]
pub struct AttendanceForm {
    value: String,
}

pub async fn attendance(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((id, cid)): Path<(i64, i64)>,
    Form(f): Form<AttendanceForm>,
) -> AppResult<Response> {
    let event = load_event(&st, id).await?;
    ctx.require(Action::MarkAttendance(event.roster_id))?;
    let value: Attendance = f.value.parse()?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    lineup::set_attendance(&mut tx, id, cid, value).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{id}")))
}
