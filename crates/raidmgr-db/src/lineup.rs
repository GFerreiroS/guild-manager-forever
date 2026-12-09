//! Convocatoria, préstamos y asistencia.

use raidmgr_domain::attendance::AttendanceCount;
use raidmgr_domain::lineup::{self as rules, Slot};
use raidmgr_domain::{Attendance, DomainError, LineupSource, LoanStatus, Role};
use serde::Serialize;
use serde_json::json;

use crate::{Change, DbResult, Tx, audit, events, instances, notifications, outbox};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct LineupSlot {
    pub event_id: i64,
    pub character_id: i64,
    pub name: String,
    pub surname: String,
    pub class_id: Option<i64>,
    pub user_id: Option<i64>,
    pub claim_status: String,
    pub role: String,
    pub source: String,
    pub loan_status: Option<String>,
    pub attendance: Option<String>,
    pub added_at: i64,
}

impl LineupSlot {
    pub fn display(&self) -> String {
        format!("{} {}", self.name, self.surname)
    }
    pub fn rule_slot(&self) -> Option<Slot> {
        Some(Slot {
            character_id: self.character_id,
            role: self.role.parse().ok()?,
            source: self.source.parse().ok()?,
            loan_status: self.loan_status.as_deref().and_then(|s| s.parse().ok()),
        })
    }
}

macro_rules! select_slots {
    ($exec:expr, $event_id:expr) => {
        sqlx::query_as!(
            LineupSlot,
            "SELECT l.event_id, l.character_id, c.name, c.surname, c.class_id, c.user_id, c.claim_status, l.role, l.source,
                    l.loan_status, l.attendance, l.added_at
             FROM lineup_slot l JOIN game_character c ON c.id = l.character_id
             WHERE l.event_id = ? AND l.removed_at IS NULL
             ORDER BY CASE l.role WHEN 'tank' THEN 0 WHEN 'heal' THEN 1 ELSE 2 END, l.added_at",
            $event_id
        )
        .fetch_all($exec)
    };
}

pub async fn for_event(pool: &sqlx::SqlitePool, event_id: i64) -> DbResult<Vec<LineupSlot>> {
    Ok(select_slots!(pool, event_id).await?)
}

async fn slots_tx(tx: &mut Tx<'_>, event_id: i64) -> DbResult<Vec<LineupSlot>> {
    Ok(select_slots!(&mut *tx.tx, event_id).await?)
}

fn rule_slots(slots: &[LineupSlot]) -> Vec<Slot> {
    slots.iter().filter_map(LineupSlot::rule_slot).collect()
}

async fn open_event(tx: &mut Tx<'_>, event_id: i64) -> DbResult<events::Event> {
    let e = events::get_tx(tx, event_id).await?;
    if !e.is_open() {
        return Err(DomainError::EventClosed.into());
    }
    Ok(e)
}

fn audit_id(event_id: i64, character_id: i64) -> String {
    format!("{event_id}:{character_id}")
}

/// Mete un pj en la convocatoria. Si no es miembro del roster, entra como préstamo pendiente
/// (con comprobación de lockout) y se avisa a su dueño.
pub async fn add(
    tx: &mut Tx<'_>,
    event_id: i64,
    character_id: i64,
    role: Role,
) -> DbResult<LineupSource> {
    let event = open_event(tx, event_id).await?;
    let slots = slots_tx(tx, event_id).await?;
    if slots.iter().any(|s| s.character_id == character_id) {
        return Err(DomainError::AlreadyInLineup.into());
    }
    rules::check_capacity(event.roster_size as u32, &rule_slots(&slots))?;
    let ch = sqlx::query!(
        "SELECT name, surname, user_id, claim_status, in_guild FROM game_character WHERE id = ?",
        character_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    if ch.in_guild == 0 {
        return Err(DomainError::CharacterLeftGuild.into());
    }
    let is_member = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM roster_member WHERE roster_id = ? AND character_id = ? AND left_at IS NULL",
        event.roster_id,
        character_id
    )
    .fetch_one(&mut *tx.tx)
    .await?
        > 0;
    let has_lockout = if is_member {
        false
    } else if let Some(instance) = event.instance_id {
        // Lectura dentro de la transacción: mismos datos que verá el commit.
        instances::locked_in_tx(tx, instance, character_id).await?
    } else {
        false
    };
    let source = rules::classify_entry(is_member, event.instance_id.is_some(), has_lockout)?;
    let loan_status = (source == LineupSource::Loan).then_some(LoanStatus::Pending.as_str());
    let (role_s, source_s) = (role.as_str(), source.as_str());
    let added_by = tx.actor.user_id();
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO lineup_slot (event_id, character_id, role, source, loan_status, added_by, added_at)
         VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (event_id, character_id) DO UPDATE SET role = excluded.role, source = excluded.source,
           loan_status = excluded.loan_status, attendance = NULL, added_by = excluded.added_by,
           added_at = excluded.added_at, removed_at = NULL",
        event_id,
        character_id,
        role_s,
        source_s,
        loan_status,
        added_by,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = json!({ "roster_id": event.roster_id, "event_id": event_id, "character_id": character_id, "role": role_s, "source": source_s, "loan_status": loan_status });
    audit::record(
        tx,
        "lineup.add",
        "lineup_slot",
        audit_id(event_id, character_id),
        None,
        Some(&after),
    )
    .await?;
    outbox::emit(tx, "lineup.changed", &json!({ "event_id": event_id })).await?;
    if source == LineupSource::Loan {
        outbox::emit(
            tx,
            "loan.requested",
            &json!({ "event_id": event_id, "character_id": character_id }),
        )
        .await?;
        if let Some(owner) = ch.user_id.filter(|_| ch.claim_status == "approved") {
            notifications::notify(tx, owner, "notif-loan-request", &json!({
                "character": format!("{} {}", ch.name, ch.surname), "roster": event.roster_name, "starts_at": event.starts_at }),
                Some(&format!("/events/{event_id}")))
            .await?;
            tx.pending.touch(Change::User(owner));
        }
    }
    tx.pending.touch(Change::Event(event_id));
    Ok(source)
}

async fn slot_tx(tx: &mut Tx<'_>, event_id: i64, character_id: i64) -> DbResult<LineupSlot> {
    slots_tx(tx, event_id)
        .await?
        .into_iter()
        .find(|s| s.character_id == character_id)
        .ok_or_else(|| DomainError::NotInLineup.into())
}

/// Saca a un pj de la convocatoria (se conserva con `removed_at`).
pub async fn remove(tx: &mut Tx<'_>, event_id: i64, character_id: i64) -> DbResult<()> {
    let event = open_event(tx, event_id).await?;
    let slot = slot_tx(tx, event_id, character_id).await?;
    let now = tx.now;
    sqlx::query!(
        "UPDATE lineup_slot SET removed_at = ? WHERE event_id = ? AND character_id = ?",
        now,
        event_id,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "lineup.remove",
        "lineup_slot",
        audit_id(event_id, character_id),
        Some(&json!({ "roster_id": event.roster_id, "role": slot.role, "source": slot.source })),
        Some(&json!({ "roster_id": event.roster_id, "removed_at": now })),
    )
    .await?;
    outbox::emit(tx, "lineup.changed", &json!({ "event_id": event_id })).await?;
    tx.pending.touch(Change::Event(event_id));
    Ok(())
}

/// Cambia el rol de una plaza.
pub async fn set_role(
    tx: &mut Tx<'_>,
    event_id: i64,
    character_id: i64,
    role: Role,
) -> DbResult<()> {
    let event = open_event(tx, event_id).await?;
    let slot = slot_tx(tx, event_id, character_id).await?;
    let role_s = role.as_str();
    sqlx::query!(
        "UPDATE lineup_slot SET role = ? WHERE event_id = ? AND character_id = ?",
        role_s,
        event_id,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "lineup.role",
        "lineup_slot",
        audit_id(event_id, character_id),
        Some(&json!({ "roster_id": event.roster_id, "role": slot.role })),
        Some(&json!({ "roster_id": event.roster_id, "role": role_s })),
    )
    .await?;
    outbox::emit(tx, "lineup.changed", &json!({ "event_id": event_id })).await?;
    tx.pending.touch(Change::Event(event_id));
    Ok(())
}

/// Publica la convocatoria y avisa a los convocados.
pub async fn publish(tx: &mut Tx<'_>, event_id: i64) -> DbResult<Vec<rules::Warning>> {
    let event = open_event(tx, event_id).await?;
    let slots = slots_tx(tx, event_id).await?;
    let warnings = rules::warnings(
        event.min_tanks as u32,
        event.min_heals as u32,
        &rule_slots(&slots),
    );
    let now = tx.now;
    sqlx::query!(
        "UPDATE raid_event SET lineup_published_at = ?, updated_at = ? WHERE id = ?",
        now,
        now,
        event_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(tx, "lineup.publish", "raid_event", event_id, Some(&json!({ "roster_id": event.roster_id, "lineup_published_at": event.lineup_published_at })), Some(&json!({ "roster_id": event.roster_id, "lineup_published_at": now, "slots": slots.len() })))
        .await?;
    outbox::emit(
        tx,
        "lineup.published",
        &json!({ "event_id": event_id, "roster_id": event.roster_id }),
    )
    .await?;
    let mut users: Vec<i64> = slots
        .iter()
        .filter(|s| s.claim_status == "approved" && s.loan_status.as_deref() != Some("declined"))
        .filter_map(|s| s.user_id)
        .collect();
    users.sort_unstable();
    users.dedup();
    let params = json!({ "roster": event.roster_name, "starts_at": event.starts_at });
    let link = format!("/events/{event_id}");
    for u in users {
        notifications::notify(tx, u, "notif-lineup-published", &params, Some(&link)).await?;
    }
    tx.pending.touch(Change::Event(event_id));
    Ok(warnings)
}

/// El prestado acepta o rechaza.
pub async fn answer_loan(
    tx: &mut Tx<'_>,
    event_id: i64,
    character_id: i64,
    accept: bool,
) -> DbResult<()> {
    let event = open_event(tx, event_id).await?;
    let slot = slot_tx(tx, event_id, character_id).await?;
    let rule = slot.rule_slot().ok_or(DomainError::NotInLineup)?;
    rules::check_loan_answer(&rule)?;
    let status = if accept {
        LoanStatus::Accepted
    } else {
        LoanStatus::Declined
    }
    .as_str();
    sqlx::query!(
        "UPDATE lineup_slot SET loan_status = ? WHERE event_id = ? AND character_id = ?",
        status,
        event_id,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "loan.answer",
        "lineup_slot",
        audit_id(event_id, character_id),
        Some(&json!({ "roster_id": event.roster_id, "loan_status": "pending" })),
        Some(&json!({ "roster_id": event.roster_id, "loan_status": status })),
    )
    .await?;
    outbox::emit(
        tx,
        "loan.answered",
        &json!({ "event_id": event_id, "character_id": character_id, "answer": status }),
    )
    .await?;
    outbox::emit(tx, "lineup.changed", &json!({ "event_id": event_id })).await?;
    tx.pending.touch(Change::Event(event_id));
    Ok(())
}

/// Marca la asistencia (después de que empiece la raid).
pub async fn set_attendance(
    tx: &mut Tx<'_>,
    event_id: i64,
    character_id: i64,
    value: Attendance,
) -> DbResult<()> {
    let event = events::get_tx(tx, event_id).await?;
    if event.status == "cancelled" {
        return Err(DomainError::EventClosed.into());
    }
    rules::check_attendance(event.starts_at, tx.now, value)?;
    let slot = slot_tx(tx, event_id, character_id).await?;
    let v = value.as_str();
    sqlx::query!(
        "UPDATE lineup_slot SET attendance = ? WHERE event_id = ? AND character_id = ?",
        v,
        event_id,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "lineup.attendance",
        "lineup_slot",
        audit_id(event_id, character_id),
        Some(&json!({ "roster_id": event.roster_id, "attendance": slot.attendance })),
        Some(&json!({ "roster_id": event.roster_id, "attendance": v })),
    )
    .await?;
    outbox::emit(tx, "lineup.changed", &json!({ "event_id": event_id })).await?;
    tx.pending.touch(Change::Event(event_id));
    Ok(())
}

/// Avisos en vivo de la convocatoria.
pub async fn warnings(
    pool: &sqlx::SqlitePool,
    event: &events::Event,
) -> DbResult<Vec<rules::Warning>> {
    let slots = for_event(pool, event.id).await?;
    Ok(rules::warnings(
        event.min_tanks as u32,
        event.min_heals as u32,
        &rule_slots(&slots),
    ))
}

/// Ids de pjs con lockout para la instancia del evento (para marcar candidatos a préstamo).
pub async fn locked_for_event(
    pool: &sqlx::SqlitePool,
    event: &events::Event,
    now: i64,
) -> DbResult<Vec<i64>> {
    match event.instance_id {
        Some(i) => instances::locked_characters(pool, i, now).await,
        None => Ok(Vec::new()),
    }
}

/// Asistencia marcada por pj en las raids (no canceladas) de un roster entre `from` y `to`.
pub async fn attendance_for_roster(
    pool: &sqlx::SqlitePool,
    roster_id: i64,
    from: i64,
    to: i64,
) -> DbResult<Vec<(i64, AttendanceCount)>> {
    let rows = sqlx::query!(
        r#"SELECT s.character_id AS "key!",
                  COALESCE(SUM(CASE WHEN s.attendance = 'present' THEN 1 ELSE 0 END), 0) AS "present!: i64",
                  COALESCE(SUM(CASE WHEN s.attendance = 'late' THEN 1 ELSE 0 END), 0) AS "late!: i64",
                  COALESCE(SUM(CASE WHEN s.attendance = 'no_show' THEN 1 ELSE 0 END), 0) AS "no_show!: i64",
                  COALESCE(SUM(CASE WHEN s.attendance = 'excused' THEN 1 ELSE 0 END), 0) AS "excused!: i64"
           FROM lineup_slot s JOIN raid_event e ON e.id = s.event_id
           WHERE e.roster_id = ? AND e.status != 'cancelled' AND e.starts_at >= ? AND e.starts_at < ?
             AND s.removed_at IS NULL AND s.attendance IS NOT NULL
           GROUP BY s.character_id"#,
        roster_id,
        from,
        to
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                r.key,
                AttendanceCount {
                    present: r.present,
                    late: r.late,
                    no_show: r.no_show,
                    excused: r.excused,
                },
            )
        })
        .collect())
}

/// Asistencia marcada de un pj por roster entre `from` y `to`.
pub async fn attendance_for_character(
    pool: &sqlx::SqlitePool,
    character_id: i64,
    from: i64,
    to: i64,
) -> DbResult<Vec<(i64, AttendanceCount)>> {
    let rows = sqlx::query!(
        r#"SELECT e.roster_id AS "key!",
                  COALESCE(SUM(CASE WHEN s.attendance = 'present' THEN 1 ELSE 0 END), 0) AS "present!: i64",
                  COALESCE(SUM(CASE WHEN s.attendance = 'late' THEN 1 ELSE 0 END), 0) AS "late!: i64",
                  COALESCE(SUM(CASE WHEN s.attendance = 'no_show' THEN 1 ELSE 0 END), 0) AS "no_show!: i64",
                  COALESCE(SUM(CASE WHEN s.attendance = 'excused' THEN 1 ELSE 0 END), 0) AS "excused!: i64"
           FROM lineup_slot s JOIN raid_event e ON e.id = s.event_id
           WHERE s.character_id = ? AND e.status != 'cancelled' AND e.starts_at >= ? AND e.starts_at < ?
             AND s.removed_at IS NULL AND s.attendance IS NOT NULL
           GROUP BY e.roster_id"#,
        character_id,
        from,
        to
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| {
            (
                r.key,
                AttendanceCount {
                    present: r.present,
                    late: r.late,
                    no_show: r.no_show,
                    excused: r.excused,
                },
            )
        })
        .collect())
}
