//! Administración: cuentas pendientes, guild, rangos, personajes, instancias, lockouts,
//! auditoría, "ver como" y desarrolladores.

use askama::Template;
use axum::Form;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::{Html, Response};
use raidmgr_db::audit::{AuditEntry, AuditFilter};
use raidmgr_db::characters::{Character, NewCharacter};
use raidmgr_db::guild::{GuildRank, GuildSettings};
use raidmgr_db::instances::{Boss, Instance, InstanceInput};
use raidmgr_db::permissions::SubjectKey;
use raidmgr_db::users::User;
use raidmgr_db::{audit, characters, guild, instances, permissions, principal, sessions, users};
use raidmgr_domain::permissions::{Access, Action, Area, AreaSet, Subject};
use raidmgr_domain::{DomainError, GuildRole, LOCALES, LockoutSource, Region};
use serde::Deserialize;

use crate::AppState;
use crate::ctx::Ctx;
use crate::error::AppResult;
use crate::page::{Page, parse_input_dt};
use crate::util::{checked, non_empty, redirect};

#[derive(Template)]
#[template(path = "admin.html")]
struct AdminIndex {
    p: Page,
    users: bool,
    pending_users: i64,
    guild: bool,
    characters: bool,
    audit: bool,
    view_as: bool,
    developers: bool,
    plugins: bool,
    /// ¿Se enseña la fila de copias de seguridad? (solo el GM y si están activadas)
    show_backup: bool,
    /// Última copia de seguridad, si ya hay alguna.
    backup: Option<raidmgr_db::backup::Latest>,
}

pub async fn index(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    let can_users = ctx.can(Action::ApproveUsers);
    let page = AdminIndex {
        users: can_users,
        pending_users: if can_users {
            users::pending_count(&st.db.read).await?
        } else {
            0
        },
        guild: ctx.can(Action::GuildSettings),
        characters: ctx.can(Action::ApproveClaims) || ctx.can(Action::ManageCharacters),
        audit: ctx.can(Action::ViewAuditAll),
        view_as: ctx.can(Action::ViewAs),
        developers: ctx.can(Action::ViewDevelopers),
        plugins: ctx.can(Action::ManagePlugins),
        p: ctx.page("admin-title").nav("admin"),
        show_backup: ctx.can(Action::GuildSettings) && st.cfg.backup_dir.is_some(),
        backup: st
            .cfg
            .backup_dir
            .as_deref()
            .filter(|_| ctx.can(Action::GuildSettings))
            .and_then(|d| raidmgr_db::backup::latest(d).ok().flatten()),
    };
    Ok(Html(page.render()?))
}

// ---------------------------------------------------------------------------
// Cuentas pendientes de aprobación
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "admin_users.html")]
struct UsersPage {
    p: Page,
    /// Cada registro pendiente con sus cuentas externas (`proveedor · nombre visible`).
    pending: Vec<(User, Vec<String>)>,
    /// A quién puede crear un enlace para cambiar la contraseña (permisos iguales o menores).
    resettable: Vec<User>,
    /// Enlace recién creado: `(nombre, enlace)`. Solo en la respuesta, nunca en la URL.
    reset_link: Option<(String, String)>,
}

/// Usuarios activos a los que quien mira puede crear un enlace de contraseña: los mismos que
/// podría "ver como" (permisos iguales o menores; el desarrollador, a cualquiera), sin él mismo.
async fn resettable(st: &AppState, ctx: &Ctx) -> AppResult<Vec<User>> {
    let mut out = Vec::new();
    for u in users::list(&st.db.read).await? {
        if u.id == ctx.user.id {
            continue;
        }
        let target = principal::load(&st.db.read, u.id, is_dev(st, &u)).await?;
        if ctx.real.can_view_as(&target) {
            out.push(u);
        }
    }
    Ok(out)
}

pub async fn users(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    users_page(&st, &ctx, None).await
}

async fn users_page(
    st: &AppState,
    ctx: &Ctx,
    reset_link: Option<(String, String)>,
) -> AppResult<Html<String>> {
    ctx.require(Action::ApproveUsers)?;
    let mut pending = Vec::new();
    for u in users::pending(&st.db.read).await? {
        let accounts = users::identities(&st.db.read, u.id)
            .await?
            .into_iter()
            .map(|i| match i.display_name {
                Some(d) => format!("{} · {d}", i.provider),
                None => i.provider,
            })
            .collect();
        pending.push((u, accounts));
    }
    Ok(Html(
        UsersPage {
            p: ctx.page("admin-users").nav("admin"),
            pending,
            resettable: resettable(st, ctx).await?,
            reset_link,
        }
        .render()?,
    ))
}

pub async fn decide_user(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ClaimDecision>,
) -> AppResult<Response> {
    ctx.require(Action::ApproveUsers)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    users::decide(&mut tx, id, f.approve == "1").await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/users"))
}

/// Un oficial crea un enlace de un solo uso (24 h) para que alguien sin correo ponga una
/// contraseña nueva (D-98). Solo para quien podría "ver como".
#[derive(Deserialize)]
pub struct ResetLinkForm {
    user: i64,
}

pub async fn reset_link(
    State(st): State<AppState>,
    ctx: Ctx,
    Form(f): Form<ResetLinkForm>,
) -> AppResult<Html<String>> {
    let id = f.user;
    ctx.require(Action::ApproveUsers)?;
    let target_user = resettable(&st, &ctx)
        .await?
        .into_iter()
        .find(|u| u.id == id)
        .ok_or(DomainError::Forbidden)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    let token = raidmgr_db::password_reset::create(
        &mut tx,
        id,
        Some(ctx.user.id),
        raidmgr_db::password_reset::OFFICER_TTL_MS,
    )
    .await?;
    tx.commit(&st.db).await?;
    let link = format!(
        "{}/password/reset/{token}",
        st.cfg.public_url.trim_end_matches('/')
    );
    users_page(&st, &ctx, Some((target_user.display(), link))).await
}

// ---------------------------------------------------------------------------
// Guild y rangos
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "admin_guild.html")]
struct GuildPage {
    p: Page,
    g: Option<GuildSettings>,
    ranks: Vec<GuildRank>,
    regions: Vec<&'static str>,
    locales: Vec<&'static str>,
    roles: Vec<&'static str>,
    default_region: String,
    default_slug: String,
    /// Paneles de plugins en el hueco `guild-page` (entidad 1: solo hay una guild).
    panels: Vec<raidmgr_plugin_host::PanelView>,
    back: &'static str,
}

pub async fn guild(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    ctx.require(Action::GuildSettings)?;
    let page = GuildPage {
        g: guild::settings(&st.db.read).await?,
        ranks: guild::ranks(&st.db.read).await?,
        regions: Region::ALL.iter().map(|r| r.as_str()).collect(),
        locales: LOCALES.to_vec(),
        roles: GuildRole::ALL.iter().map(|r| r.as_str()).collect(),
        default_region: st.cfg.region.clone(),
        default_slug: st.cfg.guild_slug.clone(),
        panels: st
            .host
            .panels_for(
                raidmgr_plugin_host::Slot::GuildPage,
                1,
                Some(ctx.viewer_id()),
                ctx.tr.lang,
                &|id| ctx.p.can_plugin(id, false),
            )
            .await,
        back: "/admin/guild",
        p: ctx.page("admin-guild").nav("admin"),
    };
    Ok(Html(page.render()?))
}

#[derive(Deserialize)]
pub struct GuildForm {
    region: String,
    guild_slug: String,
    guild_name: String,
    ruleset_id: Option<String>,
    timezone: String,
    default_locale: String,
}

pub async fn save_guild(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<GuildForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    let g = guild::save_settings(
        &mut tx,
        guild::SettingsInput {
            region: f.region,
            guild_slug: f.guild_slug,
            guild_name: f.guild_name,
            ruleset_id: f.ruleset_id.as_deref().and_then(|r| r.trim().parse().ok()),
            timezone: f.timezone.trim().to_owned(),
            default_locale: f.default_locale,
        },
    )
    .await?;
    // Con la zona horaria lista, se generan los eventos de las series.
    raidmgr_db::events::materialize_all(&mut tx, &g.timezone, st.cfg.materialize_weeks).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/guild"))
}

#[derive(Deserialize)]
pub struct RankForm {
    rank_index: i64,
    name: String,
    app_role: String,
}

pub async fn save_rank(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<RankForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let role: GuildRole = f.app_role.parse()?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    guild::set_rank(&mut tx, f.rank_index, &f.name, role).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/guild"))
}

// ---------------------------------------------------------------------------
// Permisos por rango y por cargo de roster (D-93)
// ---------------------------------------------------------------------------

/// Un área con sus interruptores.
struct PermRow {
    area: &'static str,
    has_view: bool,
    has_edit: bool,
    view: bool,
    edit: bool,
    /// Distinto del valor por defecto.
    changed: bool,
}

/// Un rango o cargo en el selector: (clave, nombre, elegido).
type SubjectTab = (String, String, bool);

#[derive(Template)]
#[template(path = "admin_permissions.html")]
struct PermissionsPage {
    p: Page,
    tabs: Vec<SubjectTab>,
    subject: String,
    name: String,
    /// Rol de la web del rango (da los valores por defecto); vacío en cargos de roster.
    role: String,
    is_gm: bool,
    roster_scope: bool,
    rows: Vec<PermRow>,
    any_changed: bool,
}

#[derive(Deserialize)]
pub struct PermQuery {
    subject: Option<String>,
    /// `plugins` para el apartado de plugins (D-94).
    view: Option<String>,
    plugin: Option<String>,
}

/// Un rango en la pestaña de un plugin.
struct PluginPermRow {
    subject: String,
    name: String,
    role: String,
    is_gm: bool,
    view: bool,
    use_: bool,
    changed: bool,
}

#[derive(Template)]
#[template(path = "admin_permissions_plugins.html")]
struct PluginPermissionsPage {
    p: Page,
    /// (id, nombre, elegido)
    tabs: Vec<SubjectTab>,
    plugin: String,
    name: String,
    description: String,
    rows: Vec<PluginPermRow>,
    any_changed: bool,
}

/// Nombre y descripción de un plugin según su manifiesto.
fn plugin_names(pl: &raidmgr_db::plugins::PluginRow) -> (String, String) {
    let m: serde_json::Value = serde_json::from_str(&pl.manifest_json).unwrap_or_default();
    let get = |ptr: &str| {
        m.pointer(ptr)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
    };
    (
        get("/plugin/name").unwrap_or_else(|| pl.id.clone()),
        get("/plugin/description").unwrap_or_default(),
    )
}

async fn plugin_permissions_page(
    st: &AppState,
    ctx: &Ctx,
    plugin: Option<&str>,
) -> AppResult<Html<String>> {
    let installed = raidmgr_db::plugins::list(&st.db.read).await?;
    let ranks = guild::ranks(&st.db.read).await?;
    let overrides = permissions::overrides(&st.db.read).await?;
    let chosen = plugin
        .and_then(|id| installed.iter().find(|pl| pl.id == id))
        .or_else(|| installed.first());
    let (name, description) = chosen.map_or_default(plugin_names);
    let plugin = chosen.map_or_default(|pl| pl.id.clone());
    let rows: Vec<PluginPermRow> = ranks
        .iter()
        .map(|r| {
            let key = SubjectKey::Rank(r.rank_index);
            let is_gm = rank_role(&ranks, r.rank_index) == GuildRole::Gm;
            let a = overrides.plugin(key, &plugin);
            PluginPermRow {
                subject: key.key(),
                name: r.name.clone(),
                role: r.app_role.clone(),
                is_gm,
                view: is_gm || a.view,
                use_: is_gm || a.edit,
                changed: !is_gm && a != Access::ALL,
            }
        })
        .collect();
    let page = PluginPermissionsPage {
        tabs: installed
            .iter()
            .map(|pl| (pl.id.clone(), plugin_names(pl).0, pl.id == plugin))
            .collect(),
        any_changed: rows.iter().any(|r| r.changed),
        rows,
        plugin,
        name,
        description,
        p: ctx.page("admin-permissions").nav("admin"),
    };
    Ok(Html(page.render()?))
}

#[derive(Deserialize)]
pub struct PluginPermForm {
    subject: String,
    plugin: String,
    /// `view` o `use`.
    field: String,
    on: Option<String>,
}

pub async fn save_plugin_permission(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<PluginPermForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let invalid = |field: &'static str, value: &str| DomainError::InvalidValue {
        field,
        value: value.to_owned(),
    };
    let key = SubjectKey::parse(&f.subject).ok_or_else(|| invalid("subject", &f.subject))?;
    let installed = raidmgr_db::plugins::list(&st.db.read).await?;
    if !installed.iter().any(|pl| pl.id == f.plugin) {
        return Err(DomainError::NotFound.into());
    }
    let on = checked(f.on.as_ref());
    let overrides = permissions::overrides(&st.db.read).await?;
    let mut access = overrides.plugin(key, &f.plugin);
    match f.field.as_str() {
        "view" => {
            access.view = on;
            // Sin ver no se puede usar.
            if !on {
                access.edit = false;
            }
        }
        "use" => access.edit = on,
        other => return Err(invalid("field", other).into()),
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    permissions::set_plugin(&mut tx, key, &f.plugin, access).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(
        &headers,
        &format!("/admin/permissions?view=plugins&plugin={}", f.plugin),
    ))
}

#[derive(Deserialize)]
pub struct PluginPermResetForm {
    plugin: String,
}

pub async fn reset_plugin_permissions(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<PluginPermResetForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    permissions::reset_plugin(&mut tx, &f.plugin).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(
        &headers,
        &format!("/admin/permissions?view=plugins&plugin={}", f.plugin),
    ))
}

/// Rol de la web de un rango (sin mapear, miembro).
fn rank_role(ranks: &[GuildRank], index: i64) -> GuildRole {
    ranks
        .iter()
        .find(|r| r.rank_index == index)
        .and_then(|r| r.app_role.parse().ok())
        .unwrap_or(GuildRole::Member)
}

fn domain_subject(ranks: &[GuildRank], key: SubjectKey) -> Subject {
    match key {
        SubjectKey::Rank(i) => Subject::Rank(rank_role(ranks, i)),
        SubjectKey::RosterLeader => Subject::RosterLeader,
        SubjectKey::RosterOfficer => Subject::RosterOfficer,
    }
}

pub async fn permissions_page(
    State(st): State<AppState>,
    ctx: Ctx,
    Query(q): Query<PermQuery>,
) -> AppResult<Html<String>> {
    ctx.require(Action::GuildSettings)?;
    if q.view.as_deref() == Some("plugins") {
        return plugin_permissions_page(&st, &ctx, q.plugin.as_deref()).await;
    }
    let ranks = guild::ranks(&st.db.read).await?;
    let overrides = permissions::overrides(&st.db.read).await?;
    let p = ctx.page("admin-permissions").nav("admin");
    let mut keys: Vec<(SubjectKey, String)> = ranks
        .iter()
        .map(|r| (SubjectKey::Rank(r.rank_index), r.name.clone()))
        .collect();
    keys.push((SubjectKey::RosterLeader, p.t("perm-roster-leader")));
    keys.push((SubjectKey::RosterOfficer, p.t("perm-roster-officer")));
    // Por defecto, el primer rango que no es el GM.
    let chosen = q
        .subject
        .as_deref()
        .and_then(SubjectKey::parse)
        .filter(|k| keys.iter().any(|(x, _)| x == k))
        .or_else(|| {
            keys.iter()
                .map(|(k, _)| *k)
                .find(|k| domain_subject(&ranks, *k) != Subject::Rank(GuildRole::Gm))
        })
        .unwrap_or(SubjectKey::RosterLeader);
    let subject = domain_subject(&ranks, chosen);
    let defaults = AreaSet::default_for(subject);
    let current = AreaSet::resolve(subject, overrides.of(chosen));
    let areas: &[Area] = if subject.is_roster() {
        &Area::ROSTER
    } else {
        &Area::ALL
    };
    let rows: Vec<PermRow> = areas
        .iter()
        .map(|&a| {
            let now = current.get(a);
            PermRow {
                area: a.as_str(),
                has_view: a.has_view(),
                has_edit: a.has_edit(),
                view: now.view,
                edit: now.edit,
                changed: now != defaults.get(a),
            }
        })
        .collect();
    let page = PermissionsPage {
        tabs: keys
            .iter()
            .map(|(k, n)| (k.key(), n.clone(), *k == chosen))
            .collect(),
        subject: chosen.key(),
        name: keys
            .iter()
            .find(|(k, _)| *k == chosen)
            .map_or_default(|(_, n)| n.clone()),
        role: match subject {
            Subject::Rank(r) => r.as_str().to_owned(),
            _ => String::new(),
        },
        is_gm: subject == Subject::Rank(GuildRole::Gm),
        roster_scope: subject.is_roster(),
        any_changed: rows.iter().any(|r| r.changed),
        rows,
        p,
    };
    Ok(Html(page.render()?))
}

#[derive(Deserialize)]
pub struct PermForm {
    subject: String,
    area: String,
    /// `view` o `edit`: el interruptor que se ha tocado.
    field: String,
    on: Option<String>,
}

pub async fn save_permission(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<PermForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let invalid = |field: &'static str, value: &str| DomainError::InvalidValue {
        field,
        value: value.to_owned(),
    };
    let key = SubjectKey::parse(&f.subject).ok_or_else(|| invalid("subject", &f.subject))?;
    let area = Area::parse(&f.area).ok_or_else(|| invalid("area", &f.area))?;
    let on = checked(f.on.as_ref());
    let ranks = guild::ranks(&st.db.read).await?;
    let subject = domain_subject(&ranks, key);
    let overrides = permissions::overrides(&st.db.read).await?;
    let mut access = AreaSet::resolve(subject, overrides.of(key)).get(area);
    match f.field.as_str() {
        "view" => {
            access.view = on;
            // Sin ver no se puede editar.
            if !on {
                access.edit = false;
            }
        }
        "edit" => access.edit = on,
        other => return Err(invalid("field", other).into()),
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    permissions::set(&mut tx, key, area, Access::normalize(access, area)).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(
        &headers,
        &format!("/admin/permissions?subject={}", key.key()),
    ))
}

#[derive(Deserialize)]
pub struct PermResetForm {
    subject: String,
}

pub async fn reset_permissions(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<PermResetForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let key = SubjectKey::parse(&f.subject).ok_or_else(|| DomainError::InvalidValue {
        field: "subject",
        value: f.subject.clone(),
    })?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    permissions::reset(&mut tx, key).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(
        &headers,
        &format!("/admin/permissions?subject={}", key.key()),
    ))
}

// ---------------------------------------------------------------------------
// Personajes
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "admin_characters.html")]
struct CharactersPage {
    p: Page,
    pending: Vec<(Character, String)>,
    all: Vec<Character>,
    ranks: Vec<GuildRank>,
    can_manage: bool,
    can_approve: bool,
    q: String,
}

#[derive(Deserialize)]
pub struct CharQuery {
    #[serde(default)]
    q: String,
}

pub async fn characters(
    State(st): State<AppState>,
    ctx: Ctx,
    Query(cq): Query<CharQuery>,
) -> AppResult<Html<String>> {
    let can_approve = ctx.can(Action::ApproveClaims);
    let can_manage = ctx.can(Action::ManageCharacters);
    if !can_approve && !can_manage {
        return Err(DomainError::Forbidden.into());
    }
    let mut pending = Vec::new();
    for c in characters::pending_claims(&st.db.read).await? {
        let who = match c.user_id {
            Some(u) => users::get(&st.db.read, u)
                .await?
                .map_or_default(|u| u.display()),
            None => String::new(),
        };
        pending.push((c, who));
    }
    let all = if cq.q.trim().is_empty() {
        characters::list(&st.db.read, 0, 300).await?
    } else {
        characters::search(&st.db.read, &cq.q, false, 100).await?
    };
    let page = CharactersPage {
        pending,
        all,
        ranks: guild::ranks(&st.db.read).await?,
        can_manage,
        can_approve,
        q: cq.q,
        p: ctx.page("admin-characters").nav("admin"),
    };
    Ok(Html(page.render()?))
}

#[derive(Deserialize)]
pub struct NewCharForm {
    name: String,
    surname: String,
    class_id: Option<String>,
    level: Option<String>,
    rank_index: Option<String>,
}

pub async fn create_character(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<NewCharForm>,
) -> AppResult<Response> {
    ctx.require(Action::ManageCharacters)?;
    let region: Region = ctx.guild()?.region.parse()?;
    let num = |v: Option<String>| non_empty(v).and_then(|s| s.parse::<i64>().ok());
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    characters::create_manual(
        &mut tx,
        NewCharacter {
            region,
            name: f.name,
            surname: f.surname,
            class_id: num(f.class_id),
            level: num(f.level),
            rank_index: num(f.rank_index),
        },
    )
    .await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/characters"))
}

#[derive(Deserialize)]
pub struct ClaimDecision {
    approve: String,
}

pub async fn decide_claim(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<ClaimDecision>,
) -> AppResult<Response> {
    ctx.require(Action::ApproveClaims)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    if f.approve == "1" {
        characters::approve_claim(&mut tx, id).await?;
    } else {
        characters::reject_claim(&mut tx, id).await?;
    }
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/characters"))
}

#[derive(Deserialize)]
pub struct CharRankForm {
    rank_index: Option<String>,
}

/// Cambiar el rango da o quita permisos: solo el GM (o el desarrollador).
pub async fn character_rank(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<CharRankForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let rank = non_empty(f.rank_index).and_then(|r| r.parse().ok());
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    characters::set_rank(&mut tx, id, rank).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/characters"))
}

pub async fn character_left(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> AppResult<Response> {
    ctx.require(Action::ManageCharacters)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    characters::mark_left_guild(&mut tx, id).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/characters"))
}

// ---------------------------------------------------------------------------
// Instancias, bosses y lockouts manuales
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "admin_instances.html")]
struct InstancesPage {
    p: Page,
    list: Vec<(Instance, Vec<Boss>)>,
    can_edit: bool,
    can_lockouts: bool,
}

pub async fn instances(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    let can_edit = ctx.can(Action::GuildSettings);
    let can_lockouts = ctx.can(Action::RecordLockouts);
    if !can_edit && !can_lockouts {
        return Err(DomainError::Forbidden.into());
    }
    let mut list = Vec::new();
    for i in instances::list(&st.db.read).await? {
        let b = instances::bosses(&st.db.read, i.id).await?;
        list.push((i, b));
    }
    Ok(Html(
        InstancesPage {
            p: ctx.page("admin-instances").nav("admin"),
            list,
            can_edit,
            can_lockouts,
        }
        .render()?,
    ))
}

#[derive(Deserialize)]
pub struct InstanceForm {
    id: Option<String>,
    name: String,
    size: i64,
    reset_period_days: i64,
    reset_anchor: String,
    lockout_group: Option<String>,
    active: Option<String>,
}

pub async fn save_instance(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<InstanceForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let anchor = parse_input_dt(&f.reset_anchor, &ctx.tz)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    instances::save(
        &mut tx,
        non_empty(f.id).and_then(|i| i.parse().ok()),
        InstanceInput {
            name: f.name,
            size: f.size,
            reset_period_days: f.reset_period_days,
            reset_anchor_at: anchor,
            lockout_group: f.lockout_group,
            active: checked(f.active.as_ref()),
        },
    )
    .await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/instances"))
}

pub async fn seed_instances(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    instances::seed_forever(&mut tx).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/instances"))
}

#[derive(Deserialize)]
pub struct BossForm {
    ordinal: i64,
    name: String,
}

pub async fn save_boss(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Form(f): Form<BossForm>,
) -> AppResult<Response> {
    ctx.require(Action::GuildSettings)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    instances::save_boss(&mut tx, id, f.ordinal, &f.name).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/instances"))
}

#[derive(Deserialize)]
pub struct LockoutForm {
    character: String,
    boss_id: i64,
}

pub async fn record_lockout(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<LockoutForm>,
) -> AppResult<Response> {
    ctx.require(Action::RecordLockouts)?;
    let region: Region = ctx.guild()?.region.parse()?;
    let mut parts = f.character.split_whitespace();
    let (Some(n), Some(s)) = (parts.next(), parts.next()) else {
        return Err(DomainError::InvalidValue {
            field: "character",
            value: f.character,
        }
        .into());
    };
    let c = characters::find(&st.db.read, region.as_str(), n, s)
        .await?
        .ok_or(DomainError::NotFound)?;
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    instances::record_kill(&mut tx, c.id, f.boss_id, LockoutSource::Manual, None).await?;
    tx.commit(&st.db).await?;
    Ok(redirect(&headers, "/admin/instances"))
}

// ---------------------------------------------------------------------------
// Auditoría
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "admin_audit.html")]
struct AuditPage {
    p: Page,
    rows: Vec<AuditEntry>,
    q: AuditQuery,
    next: Option<i64>,
}

#[derive(Deserialize, Default, Clone)]
pub struct AuditQuery {
    #[serde(default)]
    pub entity_kind: String,
    #[serde(default)]
    pub entity_id: String,
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub actor: String,
    #[serde(default)]
    pub roster: String,
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub to: String,
    pub before: Option<i64>,
}

pub async fn audit(
    State(st): State<AppState>,
    ctx: Ctx,
    Query(q): Query<AuditQuery>,
) -> AppResult<Html<String>> {
    let roster: Option<i64> = q.roster.trim().parse().ok();
    // Oficiales de guild y GM: todo. RL: lo de su roster (Q7).
    if !ctx.can(Action::ViewAuditAll) {
        match roster {
            Some(r) if ctx.can(Action::ViewAuditRoster(r)) => {}
            _ => return Err(DomainError::Forbidden.into()),
        }
    }
    let day = |s: &str, end: bool| -> Option<i64> {
        let d = raidmgr_domain::schedule::parse_date(s).ok()?;
        let d = if end { d.tomorrow().ok()? } else { d };
        raidmgr_domain::schedule::local_to_utc(d, jiff::civil::Time::midnight(), &ctx.tz).ok()
    };
    let filter = AuditFilter {
        entity_kind: non_empty(Some(q.entity_kind.clone())),
        entity_id: non_empty(Some(q.entity_id.clone())),
        actor_user_id: q.actor.trim().parse().ok(),
        action_prefix: non_empty(Some(q.action.clone())),
        from: day(&q.from, false),
        to: day(&q.to, true),
        roster_id: roster,
        before_id: q.before,
        limit: 100,
    };
    let rows = audit::search(&st.db.read, &filter).await?;
    let next = (rows.len() == 100)
        .then(|| rows.last().map(|r| r.id))
        .flatten();
    Ok(Html(
        AuditPage {
            p: ctx.page("admin-audit").nav("admin"),
            rows,
            q,
            next,
        }
        .render()?,
    ))
}

// ---------------------------------------------------------------------------
// Ver como
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "admin_view_as.html")]
struct ViewAsPage {
    p: Page,
    users: Vec<User>,
}

pub async fn view_as_page(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    ctx.real
        .can(Action::ViewAs)
        .then_some(())
        .ok_or(DomainError::Forbidden)?;
    let mut allowed = Vec::new();
    for u in users::list(&st.db.read).await? {
        let target = principal::load(&st.db.read, u.id, is_dev(&st, &u)).await?;
        if ctx.real.can_view_as(&target) {
            allowed.push(u);
        }
    }
    Ok(Html(
        ViewAsPage {
            p: ctx.page("admin-view-as").nav("admin"),
            users: allowed,
        }
        .render()?,
    ))
}

fn is_dev(st: &AppState, u: &User) -> bool {
    st.cfg.is_developer(u)
}

#[derive(Deserialize)]
pub struct ViewAsForm {
    user_id: i64,
}

pub async fn view_as_start(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
    Form(f): Form<ViewAsForm>,
) -> AppResult<Response> {
    let target_user = users::get(&st.db.read, f.user_id)
        .await?
        .ok_or(DomainError::NotFound)?;
    let target = principal::load(&st.db.read, target_user.id, is_dev(&st, &target_user)).await?;
    if !ctx.real.can_view_as(&target) {
        return Err(DomainError::Forbidden.into());
    }
    let actor = ctx.actor();
    let mut tx = st.db.begin(&actor).await?;
    audit::record_full(
        &mut tx,
        "view_as.start",
        "app_user",
        target_user.id,
        None,
        None,
        Some(target_user.id),
    )
    .await?;
    tx.commit(&st.db).await?;
    sessions::set_view_as(st.db.write_pool(), &ctx.token, Some(target_user.id)).await?;
    Ok(redirect(&headers, "/"))
}

pub async fn view_as_exit(
    State(st): State<AppState>,
    ctx: Ctx,
    headers: HeaderMap,
) -> AppResult<Response> {
    if let Some(target) = &ctx.view_as {
        let actor = ctx.actor();
        let mut tx = st.db.begin(&actor).await?;
        audit::record_full(
            &mut tx,
            "view_as.stop",
            "app_user",
            target.id,
            None,
            None,
            Some(target.id),
        )
        .await?;
        tx.commit(&st.db).await?;
    }
    sessions::set_view_as(st.db.write_pool(), &ctx.token, None).await?;
    Ok(redirect(&headers, "/admin/view-as"))
}

// ---------------------------------------------------------------------------
// Desarrolladores (solo lectura; se asignan en la configuración del servidor)
// ---------------------------------------------------------------------------

#[derive(Template)]
#[template(path = "admin_developers.html")]
struct DevelopersPage {
    p: Page,
    /// Nombre de `security.developers` y, si ya existe, la cuenta (`activa`).
    devs: Vec<(String, Option<bool>)>,
}

pub async fn developers(State(st): State<AppState>, ctx: Ctx) -> AppResult<Html<String>> {
    ctx.require(Action::ViewDevelopers)?;
    let mut devs = Vec::new();
    for name in &st.cfg.developers {
        let u = users::by_username(&st.db.read, name).await?;
        devs.push((name.clone(), u.map(|u| u.is_active())));
    }
    Ok(Html(
        DevelopersPage {
            p: ctx.page("admin-developers").nav("admin"),
            devs,
        }
        .render()?,
    ))
}
