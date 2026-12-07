//! Rosters y pertenencias.

use raidmgr_domain::roster::{
    ActiveMembership, RosterSpec, check_can_join, check_mgmt_role, check_size_change,
};
use raidmgr_domain::{DomainError, MgmtRole, RoleSet};
use serde::Serialize;
use serde_json::json;

use crate::{Change, DbResult, Tx, audit, notifications, outbox};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Roster {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub min_tanks: i64,
    pub min_heals: i64,
    pub created_at: i64,
    pub archived_at: Option<i64>,
}

/// Fila de la lista de rosters.
#[derive(Debug, Clone, Serialize)]
pub struct RosterSummary {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub archived_at: Option<i64>,
    pub leader_name: Option<String>,
    pub members: i64,
    pub next_event_at: Option<i64>,
}

/// Pertenencia activa con los datos del pj.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Member {
    pub id: i64,
    pub roster_id: i64,
    pub character_id: i64,
    pub name: String,
    pub surname: String,
    pub class_id: Option<i64>,
    pub level: Option<i64>,
    pub user_id: Option<i64>,
    pub claim_status: String,
    pub mgmt_role: String,
    pub can_tank: bool,
    pub can_heal: bool,
    pub can_dps: bool,
    pub joined_at: i64,
}

impl Member {
    pub fn roles(&self) -> RoleSet {
        RoleSet {
            tank: self.can_tank,
            heal: self.can_heal,
            dps: self.can_dps,
        }
    }
    pub fn display(&self) -> String {
        format!("{} {}", self.name, self.surname)
    }
}

pub async fn get(pool: &sqlx::SqlitePool, id: i64) -> DbResult<Option<Roster>> {
    Ok(sqlx::query_as!(Roster, "SELECT id, name, size, min_tanks, min_heals, created_at, archived_at FROM roster WHERE id = ?", id)
        .fetch_optional(pool)
        .await?)
}

async fn get_tx(tx: &mut Tx<'_>, id: i64) -> DbResult<Roster> {
    sqlx::query_as!(Roster, "SELECT id, name, size, min_tanks, min_heals, created_at, archived_at FROM roster WHERE id = ?", id)
        .fetch_optional(&mut *tx.tx)
        .await?
        .ok_or_else(|| DomainError::NotFound.into())
}

pub async fn list(
    pool: &sqlx::SqlitePool,
    include_archived: bool,
    now: i64,
) -> DbResult<Vec<RosterSummary>> {
    let inc = i64::from(include_archived);
    Ok(sqlx::query_as!(
        RosterSummary,
        r#"SELECT r.id AS "id!", r.name, r.size, r.archived_at,
                  (SELECT c.name || ' ' || c.surname FROM roster_member m JOIN game_character c ON c.id = m.character_id
                    WHERE m.roster_id = r.id AND m.left_at IS NULL AND m.mgmt_role = 'leader') AS "leader_name: String",
                  (SELECT COUNT(*) FROM roster_member m WHERE m.roster_id = r.id AND m.left_at IS NULL) AS "members!: i64",
                  (SELECT MIN(e.starts_at) FROM raid_event e WHERE e.roster_id = r.id AND e.status = 'scheduled' AND e.starts_at >= ?) AS "next_event_at: i64"
           FROM roster r
           WHERE (? = 1 OR r.archived_at IS NULL)
           ORDER BY r.size, r.name COLLATE NOCASE"#,
        now,
        inc
    )
    .fetch_all(pool)
    .await?)
}

pub async fn members(pool: &sqlx::SqlitePool, roster_id: i64) -> DbResult<Vec<Member>> {
    Ok(sqlx::query_as!(
        Member,
        r#"SELECT m.id AS "id!", m.roster_id, m.character_id, c.name, c.surname, c.class_id, c.level, c.user_id,
                  c.claim_status, m.mgmt_role, m.can_tank AS "can_tank: bool", m.can_heal AS "can_heal: bool",
                  m.can_dps AS "can_dps: bool", m.joined_at
           FROM roster_member m JOIN game_character c ON c.id = m.character_id
           WHERE m.roster_id = ? AND m.left_at IS NULL
           ORDER BY CASE m.mgmt_role WHEN 'leader' THEN 0 WHEN 'officer' THEN 1 ELSE 2 END, c.name"#,
        roster_id
    )
    .fetch_all(pool)
    .await?)
}

async fn member_tx(tx: &mut Tx<'_>, roster_id: i64, character_id: i64) -> DbResult<Member> {
    sqlx::query_as!(
        Member,
        r#"SELECT m.id AS "id!", m.roster_id, m.character_id, c.name, c.surname, c.class_id, c.level, c.user_id,
                  c.claim_status, m.mgmt_role, m.can_tank AS "can_tank: bool", m.can_heal AS "can_heal: bool",
                  m.can_dps AS "can_dps: bool", m.joined_at
           FROM roster_member m JOIN game_character c ON c.id = m.character_id
           WHERE m.roster_id = ? AND m.character_id = ? AND m.left_at IS NULL"#,
        roster_id,
        character_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or_else(|| DomainError::NotMember.into())
}

/// Pertenencia activa de un pj en un roster, si la hay.
pub async fn membership(
    pool: &sqlx::SqlitePool,
    roster_id: i64,
    character_id: i64,
) -> DbResult<Option<Member>> {
    Ok(sqlx::query_as!(
        Member,
        r#"SELECT m.id AS "id!", m.roster_id, m.character_id, c.name, c.surname, c.class_id, c.level, c.user_id,
                  c.claim_status, m.mgmt_role, m.can_tank AS "can_tank: bool", m.can_heal AS "can_heal: bool",
                  m.can_dps AS "can_dps: bool", m.joined_at
           FROM roster_member m JOIN game_character c ON c.id = m.character_id
           WHERE m.roster_id = ? AND m.character_id = ? AND m.left_at IS NULL"#,
        roster_id,
        character_id
    )
    .fetch_optional(pool)
    .await?)
}

/// Pertenencias activas de un pj (con el nombre del roster).
pub async fn active_memberships(
    pool: &sqlx::SqlitePool,
    character_id: i64,
) -> DbResult<Vec<(ActiveMembership, String)>> {
    let rows = sqlx::query!(
        "SELECT m.roster_id, r.name, m.roster_size, m.mgmt_role FROM roster_member m JOIN roster r ON r.id = m.roster_id
         WHERE m.character_id = ? AND m.left_at IS NULL ORDER BY m.roster_size",
        character_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                ActiveMembership {
                    roster_id: r.roster_id,
                    roster_name: r.name,
                    roster_size: r.roster_size as u32,
                },
                r.mgmt_role,
            )
        })
        .collect())
}

async fn active_memberships_tx(
    tx: &mut Tx<'_>,
    character_id: i64,
) -> DbResult<Vec<ActiveMembership>> {
    let rows = sqlx::query!(
        "SELECT m.roster_id, r.name, m.roster_size FROM roster_member m JOIN roster r ON r.id = m.roster_id
         WHERE m.character_id = ? AND m.left_at IS NULL",
        character_id
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| ActiveMembership {
            roster_id: r.roster_id,
            roster_name: r.name,
            roster_size: r.roster_size as u32,
        })
        .collect())
}

async fn leader_tx(tx: &mut Tx<'_>, roster_id: i64) -> DbResult<Option<i64>> {
    Ok(sqlx::query_scalar!(
        "SELECT character_id FROM roster_member WHERE roster_id = ? AND mgmt_role = 'leader' AND left_at IS NULL",
        roster_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?)
}

/// ¿Tiene el roster RL?
pub async fn has_leader(pool: &sqlx::SqlitePool, roster_id: i64) -> DbResult<bool> {
    let n = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM roster_member WHERE roster_id = ? AND mgmt_role = 'leader' AND left_at IS NULL",
        roster_id
    )
    .fetch_one(pool)
    .await?;
    Ok(n > 0)
}

async fn ensure_open(tx: &mut Tx<'_>, roster_id: i64) -> DbResult<Roster> {
    let r = get_tx(tx, roster_id).await?;
    if r.archived_at.is_some() {
        return Err(DomainError::RosterArchived.into());
    }
    Ok(r)
}

async fn name_taken(tx: &mut Tx<'_>, name: &str, except: i64) -> DbResult<bool> {
    let n = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM roster WHERE name = ? COLLATE NOCASE AND id <> ?",
        name,
        except
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    Ok(n > 0)
}

pub async fn create(tx: &mut Tx<'_>, spec: RosterSpec, allowed_sizes: &[u32]) -> DbResult<Roster> {
    let spec = spec.validate(allowed_sizes)?;
    if name_taken(tx, &spec.name, 0).await? {
        return Err(DomainError::RosterNameTaken.into());
    }
    let now = tx.now;
    let (size, t, h) = (
        i64::from(spec.size),
        i64::from(spec.min_tanks),
        i64::from(spec.min_heals),
    );
    let id = sqlx::query_scalar!(
        r#"INSERT INTO roster (name, size, min_tanks, min_heals, created_at) VALUES (?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        spec.name,
        size,
        t,
        h,
        now
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    let r = get_tx(tx, id).await?;
    audit::record(tx, "roster.create", "roster", id, None, Some(&json!(r))).await?;
    outbox::emit(tx, "roster.created", &json!({ "roster_id": id })).await?;
    // Un roster nuevo no tiene RL: puesto vacante.
    leader_vacant(tx, id).await?;
    tx.pending.touch(Change::Roster(id));
    Ok(r)
}

/// Cambia nombre, tamaño (solo sin miembros) y mínimos.
pub async fn update(
    tx: &mut Tx<'_>,
    roster_id: i64,
    spec: RosterSpec,
    allowed_sizes: &[u32],
) -> DbResult<Roster> {
    let before = ensure_open(tx, roster_id).await?;
    let spec = spec.validate(allowed_sizes)?;
    let active = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM roster_member WHERE roster_id = ? AND left_at IS NULL",
        roster_id
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    check_size_change(before.size as u32, spec.size, active as u32)?;
    if name_taken(tx, &spec.name, roster_id).await? {
        return Err(DomainError::RosterNameTaken.into());
    }
    let (size, t, h) = (
        i64::from(spec.size),
        i64::from(spec.min_tanks),
        i64::from(spec.min_heals),
    );
    sqlx::query!(
        "UPDATE roster SET name = ?, size = ?, min_tanks = ?, min_heals = ? WHERE id = ?",
        spec.name,
        size,
        t,
        h,
        roster_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = get_tx(tx, roster_id).await?;
    audit::record(
        tx,
        "roster.update",
        "roster",
        roster_id,
        Some(&json!(before)),
        Some(&json!(after)),
    )
    .await?;
    outbox::emit(tx, "roster.updated", &json!({ "roster_id": roster_id })).await?;
    tx.pending.touch(Change::Roster(roster_id));
    Ok(after)
}

/// Archiva: cierra pertenencias, archiva series y cancela los eventos futuros.
pub async fn archive(tx: &mut Tx<'_>, roster_id: i64) -> DbResult<()> {
    let before = ensure_open(tx, roster_id).await?;
    let now = tx.now;
    sqlx::query!(
        "UPDATE roster SET archived_at = ? WHERE id = ?",
        now,
        roster_id
    )
    .execute(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "UPDATE roster_member SET left_at = ?, left_reason = 'roster_archived' WHERE roster_id = ? AND left_at IS NULL",
        now,
        roster_id
    )
    .execute(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "UPDATE event_series SET archived_at = ? WHERE roster_id = ? AND archived_at IS NULL",
        now,
        roster_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let cancelled = sqlx::query_scalar!(
        r#"UPDATE raid_event SET status = 'cancelled', updated_at = ?1
           WHERE roster_id = ?2 AND status = 'scheduled' AND starts_at > ?1 RETURNING id AS "id!""#,
        now,
        roster_id
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "roster.archive",
        "roster",
        roster_id,
        Some(&json!(before)),
        Some(&json!({ "archived_at": now, "cancelled_events": cancelled })),
    )
    .await?;
    outbox::emit(tx, "roster.archived", &json!({ "roster_id": roster_id })).await?;
    for e in cancelled {
        outbox::emit(
            tx,
            "event.cancelled",
            &json!({ "event_id": e, "roster_id": roster_id }),
        )
        .await?;
        tx.pending.touch(Change::Event(e));
    }
    tx.pending.touch(Change::Roster(roster_id));
    Ok(())
}

/// Alta de un pj en el roster.
pub async fn add_member(
    tx: &mut Tx<'_>,
    roster_id: i64,
    character_id: i64,
    roles: RoleSet,
    role: MgmtRole,
) -> DbResult<()> {
    let roster = ensure_open(tx, roster_id).await?;
    let ch = sqlx::query!(
        "SELECT in_guild FROM game_character WHERE id = ?",
        character_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    if ch.in_guild == 0 {
        return Err(DomainError::CharacterLeftGuild.into());
    }
    let roles = RoleSet::new(roles.tank, roles.heal, roles.dps)?;
    let current = active_memberships_tx(tx, character_id).await?;
    check_can_join(&current, roster_id, roster.size as u32)?;
    let leader = leader_tx(tx, roster_id).await?;
    check_mgmt_role(role, character_id, leader)?;
    let now = tx.now;
    let role_s = role.as_str();
    let (t, h, d) = (
        i64::from(roles.tank),
        i64::from(roles.heal),
        i64::from(roles.dps),
    );
    sqlx::query!(
        "INSERT INTO roster_member (roster_id, roster_size, character_id, mgmt_role, can_tank, can_heal, can_dps, joined_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        roster_id,
        roster.size,
        character_id,
        role_s,
        t,
        h,
        d,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    let m = member_tx(tx, roster_id, character_id).await?;
    audit::record(
        tx,
        "roster_member.add",
        "roster_member",
        m.id,
        None,
        Some(&json!(m)),
    )
    .await?;
    outbox::emit(
        tx,
        "roster_member.joined",
        &json!({ "roster_id": roster_id, "character_id": character_id }),
    )
    .await?;
    tx.pending.touch(Change::Roster(roster_id));
    Ok(())
}

/// Baja de un pj del roster (se conserva la fila con `left_at`).
pub async fn remove_member(tx: &mut Tx<'_>, roster_id: i64, character_id: i64) -> DbResult<()> {
    let m = member_tx(tx, roster_id, character_id).await?;
    let now = tx.now;
    sqlx::query!(
        "UPDATE roster_member SET left_at = ?, left_reason = 'removed' WHERE id = ?",
        now,
        m.id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "roster_member.remove",
        "roster_member",
        m.id,
        Some(&json!(m)),
        Some(&json!({ "left_at": now, "left_reason": "removed", "roster_id": roster_id })),
    )
    .await?;
    outbox::emit(
        tx,
        "roster_member.left",
        &json!({ "roster_id": roster_id, "character_id": character_id }),
    )
    .await?;
    if m.mgmt_role == MgmtRole::Leader.as_str() {
        leader_vacant(tx, roster_id).await?;
    }
    tx.pending.touch(Change::Roster(roster_id));
    Ok(())
}

/// Cambia el cargo (RL / oficial / miembro).
pub async fn set_mgmt_role(
    tx: &mut Tx<'_>,
    roster_id: i64,
    character_id: i64,
    role: MgmtRole,
) -> DbResult<()> {
    ensure_open(tx, roster_id).await?;
    let m = member_tx(tx, roster_id, character_id).await?;
    let leader = leader_tx(tx, roster_id).await?;
    check_mgmt_role(role, character_id, leader)?;
    let role_s = role.as_str();
    sqlx::query!(
        "UPDATE roster_member SET mgmt_role = ? WHERE id = ?",
        role_s,
        m.id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "roster_member.mgmt_role",
        "roster_member",
        m.id,
        Some(&json!({ "mgmt_role": m.mgmt_role, "roster_id": roster_id })),
        Some(&json!({ "mgmt_role": role_s, "roster_id": roster_id })),
    )
    .await?;
    outbox::emit(tx, "roster.updated", &json!({ "roster_id": roster_id })).await?;
    if m.mgmt_role == MgmtRole::Leader.as_str() && role != MgmtRole::Leader {
        leader_vacant(tx, roster_id).await?;
    }
    tx.pending.touch(Change::Roster(roster_id));
    Ok(())
}

/// Cambia los roles posibles.
pub async fn set_roles(
    tx: &mut Tx<'_>,
    roster_id: i64,
    character_id: i64,
    roles: RoleSet,
) -> DbResult<()> {
    ensure_open(tx, roster_id).await?;
    let roles = RoleSet::new(roles.tank, roles.heal, roles.dps)?;
    let m = member_tx(tx, roster_id, character_id).await?;
    let (t, h, d) = (
        i64::from(roles.tank),
        i64::from(roles.heal),
        i64::from(roles.dps),
    );
    sqlx::query!(
        "UPDATE roster_member SET can_tank = ?, can_heal = ?, can_dps = ? WHERE id = ?",
        t,
        h,
        d,
        m.id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(tx, "roster_member.roles", "roster_member", m.id,
        Some(&json!({ "roster_id": roster_id, "can_tank": m.can_tank, "can_heal": m.can_heal, "can_dps": m.can_dps })),
        Some(&json!({ "roster_id": roster_id, "can_tank": roles.tank, "can_heal": roles.heal, "can_dps": roles.dps })))
        .await?;
    outbox::emit(
        tx,
        "roster_member.role_changed",
        &json!({ "roster_id": roster_id, "character_id": character_id }),
    )
    .await?;
    tx.pending.touch(Change::Roster(roster_id));
    Ok(())
}

/// El roster se ha quedado sin RL: evento y aviso a los GM.
pub(crate) async fn leader_vacant(tx: &mut Tx<'_>, roster_id: i64) -> DbResult<()> {
    let name = sqlx::query_scalar!("SELECT name FROM roster WHERE id = ?", roster_id)
        .fetch_one(&mut *tx.tx)
        .await?;
    outbox::emit(
        tx,
        "roster.leader_vacant",
        &json!({ "roster_id": roster_id }),
    )
    .await?;
    notifications::notify_gms(
        tx,
        "notif-roster-leader-vacant",
        &json!({ "roster": name }),
        Some(&format!("/rosters/{roster_id}")),
    )
    .await
}

/// Rosters activos sin RL (para el aviso diario).
pub async fn without_leader(pool: &sqlx::SqlitePool) -> DbResult<Vec<(i64, String)>> {
    let rows = sqlx::query!(
        r#"SELECT r.id AS "id!", r.name FROM roster r WHERE r.archived_at IS NULL AND NOT EXISTS
           (SELECT 1 FROM roster_member m WHERE m.roster_id = r.id AND m.mgmt_role = 'leader' AND m.left_at IS NULL)"#
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| (r.id, r.name)).collect())
}
