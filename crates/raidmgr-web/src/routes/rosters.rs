//! Rosters: lista, detalle, miembros, cargos, roles posibles, series y eventos.

use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{Html, Response};
use raidmgr_db::characters::Character;
use raidmgr_db::events::{Event, Series};
use raidmgr_db::instances::Instance;
use raidmgr_db::rosters::{Member, Roster, RosterSummary};
use raidmgr_db::{characters, events, instances, lineup, rosters};
use raidmgr_domain::attendance::{self, AttendanceCount};
use raidmgr_domain::permissions::Action;
use raidmgr_domain::roster::RosterSpec;
use raidmgr_domain::{DomainError, MgmtRole, Region, RoleSet};
use raidmgr_plugin_host::{PanelView, Slot};
use serde::Deserialize;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::{Page, parse_input_dt};
use crate::util::{checked, non_empty, redirect};

pub struct SizeGroup {
    pub size: i64,
    pub rosters: Vec<RosterSummary>,
}

#[derive(Template)]
#[template(path = "rosters.html")]
struct RostersPage {
    p: Page,
    groups: Vec<SizeGroup>,
    can_create: bool,
    sizes: Vec<u32>,
}

pub async fn list(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    let now = raidmgr_db::now_ms();
    let all = rosters::list(&st.db.read, false, now).await?;
    let mut groups: Vec<SizeGroup> = Vec::new();
    for r in all {
        match groups.iter_mut().find(|g| g.size == r.size) {
            Some(g) => g.rosters.push(r),
            None => groups.push(SizeGroup {
                size: r.size,
                rosters: vec![r],
            }),
        }
    }
    let page = RostersPage {
        can_create: ctx.can(Action::ManageRosters),
        sizes: st.cfg.allowed_sizes.clone(),
        groups,
        p: ctx.page("rosters-title").nav("rosters"),
    };
    Ok(Html(page.render()?))
}

#[derive(Deserialize)]
pub struct RosterForm {
    name: String,
    size: u32,
    #[serde(default)]
    min_tanks: u32,
    #[serde(default)]
    min_heals: u32,
}

pub async fn create(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<RosterForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManageRosters)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    let r = rosters::create(
        &mut tx,
        RosterSpec {
            name: f.name,
            size: f.size,
            min_tanks: f.min_tanks,
            min_heals: f.min_heals,
        },
        &st.cfg.allowed_sizes,
    )
    .await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/rosters/{}", r.id)))
}

/// Asistencia de un miembro en la ventana elegida.
pub struct AttRow {
    pub character_id: i64,
    pub class_id: Option<i64>,
    pub name: String,
    pub count: AttendanceCount,
}

#[derive(Deserialize, Default)]
pub struct RosterQuery {
    weeks: Option<i64>,
}

pub struct MemberRow {
    pub m: Member,
    pub can_remove: bool,
    pub mgmt_options: Vec<&'static str>,
}

#[derive(Template)]
#[template(path = "roster.html")]
struct RosterPage {
    p: Page,
    r: Roster,
    leader: Option<String>,
    members: Vec<MemberRow>,
    series: Vec<Series>,
    upcoming: Vec<Event>,
    instances: Vec<Instance>,
    candidates: Vec<String>,
    panels: Vec<PanelView>,
    attendance: Vec<AttRow>,
    show_attendance: bool,
    weeks: i64,
    can_edit: bool,
    can_archive: bool,
    can_members: bool,
    can_schedule: bool,
    can_roles: bool,
    add_roles: Vec<&'static str>,
    weekdays: Vec<(u8, String)>,
    today: String,
}

impl RosterPage {
    /// `(semanas, elegida)` para los enlaces del periodo.
    fn weeks_options(&self) -> Vec<(i64, bool)> {
        attendance::WINDOW_WEEKS
            .iter()
            .map(|w| (*w, *w == self.weeks))
            .collect()
    }

    fn any_attendance(&self) -> bool {
        self.attendance
            .iter()
            .any(|a| a.count.counted() + a.count.excused > 0)
    }

    fn back(&self) -> String {
        format!("/rosters/{}", self.r.id)
    }

    /// Miembros que pueden hacer un rol (`tank`, `heal`, `dps`).
    fn can_count(&self, role: &str) -> usize {
        self.members
            .iter()
            .filter(|row| match role {
                "tank" => row.m.can_tank,
                "heal" => row.m.can_heal,
                _ => row.m.can_dps,
            })
            .count()
    }
}

async fn load_roster(st: &AppState, id: i64) -> AppResult<Roster> {
    Ok(rosters::get(&st.db.read, id)
        .await?
        .ok_or(DomainError::NotFound)?)
}

pub async fn detail(
    State(st): State<AppState>,
    ctx: Ctx,
    Path(id): Path<i64>,
    Query(q): Query<RosterQuery>,
) -> AppResult<Html<String>> {
    let r = load_roster(&st, id).await?;
    let now = raidmgr_db::now_ms();
    let has_leader = rosters::has_leader(&st.db.read, id).await?;
    let open = r.archived_at.is_none();
    let can_members = open && ctx.can(Action::ManageMembers(id));
    let can_leader = open && ctx.can(Action::AssignLeader(id));
    let can_officer = open && ctx.can(Action::AssignOfficer(id));
    let members_raw = rosters::members(&st.db.read, id).await?;
    let leader = members_raw
        .iter()
        .find(|m| m.mgmt_role == "leader")
        .map(Member::display);
    let weeks = attendance::window_weeks(q.weeks);
    let show_attendance = ctx.can(Action::ViewAttendance(id));
    let counts = if show_attendance {
        lineup::attendance_for_roster(&st.db.read, id, now - weeks * 7 * 86_400_000, now).await?
    } else {
        Vec::new()
    };
    let attendance = members_raw
        .iter()
        .filter(|_| show_attendance)
        .map(|m| AttRow {
            character_id: m.character_id,
            class_id: m.class_id,
            name: m.display(),
            count: counts
                .iter()
                .find(|(c, _)| *c == m.character_id)
                .map_or_default(|(_, n)| *n),
        })
        .collect();
    let members = members_raw
        .into_iter()
        .map(|m| {
            let mut opts = Vec::new();
            let current_needs = match m.mgmt_role.as_str() {
                "leader" => can_leader,
                "officer" => can_officer,
                _ => can_officer || can_leader,
            };
            if current_needs {
                if can_leader && (m.mgmt_role == "leader" || !has_leader) {
                    opts.push("leader");
                }
                if can_officer {
                    opts.push("officer");
                }
                opts.push("member");
            }
            MemberRow {
                can_remove: can_members && (m.mgmt_role != "leader" || can_leader),
                mgmt_options: opts,
                m,
            }
        })
        .collect();
    let mut add_roles = vec!["member"];
    if can_officer {
        add_roles.push("officer");
    }
    if can_leader && !has_leader {
        add_roles.push("leader");
    }
    // Candidatos: pjs de la guild que no están en un roster de este tamaño.
    let candidates = if can_members {
        characters::free_for_size(&st.db.read, r.size)
            .await?
            .iter()
            .map(Character::display)
            .collect()
    } else {
        Vec::new()
    };
    let page = ctx
        .page("roster-title")
        .nav("rosters")
        .title_raw(r.name.clone());
    let weekdays = (1..=7u8)
        .map(|d| (d, ctx.tr.t(&format!("wd-long-{d}"))))
        .collect();
    let today = raidmgr_domain::schedule::local_date(now, &ctx.tz)?.to_string();
    let panels = st
        .host
        .panels_for(
            Slot::RosterPage,
            id,
            Some(ctx.viewer_id()),
            ctx.tr.lang,
            &|id| ctx.p.can_plugin(id, false),
        )
        .await;
    let tpl = RosterPage {
        can_edit: open && ctx.can(Action::SetMinimums(id)),
        can_archive: open && ctx.can(Action::ManageRosters),
        can_schedule: open
            && ctx.can(Action::ManageSchedule {
                roster_id: id,
                has_leader,
            }),
        can_roles: can_members,
        can_members,
        leader,
        members,
        series: events::series_for_roster(&st.db.read, id).await?,
        upcoming: events::upcoming_for_roster(&st.db.read, id, now, 12).await?,
        instances: instances::list(&st.db.read)
            .await?
            .into_iter()
            .filter(|i| i.active)
            .collect(),
        candidates,
        panels,
        attendance,
        show_attendance,
        weeks,
        add_roles,
        weekdays,
        today,
        r,
        p: page,
    };
    Ok(Html(tpl.render()?))
}

pub async fn update(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<RosterForm>,
) -> AppResult<Response> {
    ctx.require(Action::SetMinimums(id))?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    rosters::update(
        &mut tx,
        id,
        RosterSpec {
            name: f.name,
            size: f.size,
            min_tanks: f.min_tanks,
            min_heals: f.min_heals,
        },
        &st.cfg.allowed_sizes,
    )
    .await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/rosters/{id}")))
}

pub async fn archive(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    ctx.require(Action::ManageRosters)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    rosters::archive(&mut tx, id).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/rosters"))
}

#[derive(Deserialize)]
pub struct AddMemberForm {
    character: String,
    mgmt_role: Option<String>,
    can_tank: Option<String>,
    can_heal: Option<String>,
    can_dps: Option<String>,
}

/// "Nombre Apellido" → pj de la región de la guild.
async fn resolve_character(st: &AppState, ctx: &Ctx, text: &str) -> AppResult<i64> {
    let region: Region = ctx.guild()?.region.parse()?;
    let mut parts = text.split_whitespace();
    let (Some(name), Some(surname), None) = (parts.next(), parts.next(), parts.next()) else {
        return Err(DomainError::InvalidValue {
            field: "character",
            value: text.to_owned(),
        }
        .into());
    };
    let c = characters::find(&st.db.read, region.as_str(), name, surname)
        .await?
        .ok_or(DomainError::NotFound)?;
    Ok(c.id)
}

fn mgmt_permission(id: i64, role: MgmtRole) -> Action {
    match role {
        MgmtRole::Leader => Action::AssignLeader(id),
        MgmtRole::Officer => Action::AssignOfficer(id),
        MgmtRole::Member => Action::ManageMembers(id),
    }
}

pub async fn add_member(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<AddMemberForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManageMembers(id))?;
    let role: MgmtRole = f.mgmt_role.as_deref().unwrap_or("member").parse()?;
    ctx.require(mgmt_permission(id, role))?;
    let cid = resolve_character(&st, &ctx, &f.character).await?;
    let roles = RoleSet {
        tank: checked(f.can_tank.as_ref()),
        heal: checked(f.can_heal.as_ref()),
        dps: checked(f.can_dps.as_ref()),
    };
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    rosters::add_member(&mut tx, id, cid, roles, role).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/rosters/{id}")))
}

pub async fn remove_member(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((id, cid)): Path<(i64, i64)>,
) -> AppResult<Response> {
    ctx.require(Action::ManageMembers(id))?;
    if let Some(m) = rosters::membership(&st.db.read, id, cid).await?
        && m.mgmt_role == "leader"
    {
        ctx.require(Action::AssignLeader(id))?;
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    rosters::remove_member(&mut tx, id, cid).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/rosters/{id}")))
}

#[derive(Deserialize)]
pub struct MgmtForm {
    mgmt_role: String,
}

pub async fn set_mgmt(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((id, cid)): Path<(i64, i64)>,
    Form(f): Form<MgmtForm>,
) -> AppResult<Response> {
    let role: MgmtRole = f.mgmt_role.parse()?;
    let current = rosters::membership(&st.db.read, id, cid)
        .await?
        .ok_or(DomainError::NotMember)?;
    let current: MgmtRole = current.mgmt_role.parse()?;
    // Quitar un cargo exige el mismo permiso que darlo.
    ctx.require(mgmt_permission(id, current))?;
    ctx.require(mgmt_permission(id, role))?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    rosters::set_mgmt_role(&mut tx, id, cid, role).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/rosters/{id}")))
}

#[derive(Deserialize)]
pub struct RolesForm {
    #[serde(rename = "can_tank")]
    tank: Option<String>,
    #[serde(rename = "can_heal")]
    heal: Option<String>,
    #[serde(rename = "can_dps")]
    dps: Option<String>,
}

pub async fn set_roles(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((id, cid)): Path<(i64, i64)>,
    Form(f): Form<RolesForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManageMembers(id))?;
    let roles = RoleSet {
        tank: checked(f.tank.as_ref()),
        heal: checked(f.heal.as_ref()),
        dps: checked(f.dps.as_ref()),
    };
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    rosters::set_roles(&mut tx, id, cid, roles).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/rosters/{id}")))
}

async fn require_schedule(st: &AppState, ctx: &Ctx, id: i64) -> AppResult<()> {
    let has_leader = rosters::has_leader(&st.db.read, id).await?;
    ctx.require(Action::ManageSchedule {
        roster_id: id,
        has_leader,
    })
}

#[derive(Deserialize)]
pub struct SeriesForm {
    weekday: u8,
    local_time: String,
    duration_min: i64,
    instance_id: Option<String>,
    title: Option<String>,
    starts_on: String,
    ends_on: Option<String>,
}

fn opt_id(v: Option<&String>) -> Option<i64> {
    v.and_then(|s| s.trim().parse().ok())
}

pub async fn create_series(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<SeriesForm>,
) -> AppResult<Response> {
    require_schedule(&st, &ctx, id).await?;
    let tz = ctx.guild()?.timezone.clone();
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    events::create_series(
        &mut tx,
        events::SeriesInput {
            roster_id: id,
            instance_id: opt_id(f.instance_id.as_ref()),
            title: non_empty(f.title),
            weekday: f.weekday,
            local_time: f.local_time,
            duration_min: f.duration_min,
            starts_on: f.starts_on,
            ends_on: non_empty(f.ends_on),
        },
        &tz,
        st.cfg.materialize_weeks,
    )
    .await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/rosters/{id}")))
}

pub async fn archive_series(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path((id, sid)): Path<(i64, i64)>,
) -> AppResult<Response> {
    require_schedule(&st, &ctx, id).await?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    let roster = events::archive_series(&mut tx, sid).await?;
    if roster != id {
        return Err(DomainError::NotFound.into());
    }
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/rosters/{id}")))
}

#[derive(Deserialize)]
pub struct EventForm {
    pub starts_at: String,
    pub duration_min: i64,
    pub instance_id: Option<String>,
    pub title: Option<String>,
    pub notes: Option<String>,
}

impl EventForm {
    pub fn input(self, ctx: &Ctx) -> AppResult<events::EventInput> {
        Ok(events::EventInput {
            instance_id: opt_id(self.instance_id.as_ref()),
            title: non_empty(self.title),
            starts_at: parse_input_dt(&self.starts_at, &ctx.tz)?,
            duration_min: self.duration_min,
            notes: non_empty(self.notes),
        })
    }
}

pub async fn create_event(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<EventForm>,
) -> AppResult<Response> {
    require_schedule(&st, &ctx, id).await?;
    let input = f.input(&ctx)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    let eid = events::create_event(&mut tx, id, input).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, &format!("/events/{eid}")))
}
