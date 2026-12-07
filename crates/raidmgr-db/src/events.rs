//! Series y eventos de raid.

use jiff::ToSpan;
use raidmgr_domain::schedule::{self, SeriesRule};
use raidmgr_domain::{DomainError, EventStatus};
use serde::Serialize;
use serde_json::json;

use crate::{Change, DbResult, Tx, audit, notifications, outbox};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Series {
    pub id: i64,
    pub roster_id: i64,
    pub instance_id: Option<i64>,
    pub instance_name: Option<String>,
    pub title: Option<String>,
    pub weekday: i64,
    pub local_time: String,
    pub duration_min: i64,
    pub starts_on: String,
    pub ends_on: Option<String>,
    pub archived_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Event {
    pub id: i64,
    pub roster_id: i64,
    pub roster_name: String,
    pub roster_size: i64,
    pub min_tanks: i64,
    pub min_heals: i64,
    pub series_id: Option<i64>,
    pub occurrence_date: Option<String>,
    pub instance_id: Option<i64>,
    pub instance_name: Option<String>,
    pub title: Option<String>,
    pub starts_at: i64,
    pub duration_min: i64,
    pub status: String,
    pub lineup_published_at: Option<i64>,
    pub notes: Option<String>,
}

impl Event {
    pub fn is_open(&self) -> bool {
        self.status == EventStatus::Scheduled.as_str()
    }
    pub fn ends_at(&self) -> i64 {
        self.starts_at + self.duration_min * 60_000
    }
}

macro_rules! select_event {
    ($tail:literal $(, $arg:expr)*) => {
        sqlx::query_as!(
            Event,
            r#"SELECT e.id AS "id!", e.roster_id, r.name AS roster_name, r.size AS roster_size, r.min_tanks, r.min_heals,
                      e.series_id, e.occurrence_date, e.instance_id, i.name AS "instance_name: String", e.title,
                      e.starts_at, e.duration_min, e.status, e.lineup_published_at, e.notes
               FROM raid_event e JOIN roster r ON r.id = e.roster_id LEFT JOIN instance i ON i.id = e.instance_id "# + $tail
            $(, $arg)*
        )
    };
}

pub async fn get(pool: &sqlx::SqlitePool, id: i64) -> DbResult<Option<Event>> {
    Ok(select_event!("WHERE e.id = ?", id)
        .fetch_optional(pool)
        .await?)
}

pub(crate) async fn get_tx(tx: &mut Tx<'_>, id: i64) -> DbResult<Event> {
    select_event!("WHERE e.id = ?", id)
        .fetch_optional(&mut *tx.tx)
        .await?
        .ok_or_else(|| DomainError::NotFound.into())
}

/// Eventos entre dos instantes (opcionalmente de un roster).
pub async fn between(
    pool: &sqlx::SqlitePool,
    from: i64,
    to: i64,
    roster_id: Option<i64>,
) -> DbResult<Vec<Event>> {
    Ok(select_event!("WHERE e.starts_at >= ? AND e.starts_at < ? AND (? IS NULL OR e.roster_id = ?4) ORDER BY e.starts_at", from, to, roster_id, roster_id)
        .fetch_all(pool)
        .await?)
}

/// Próximos eventos de un roster.
pub async fn upcoming_for_roster(
    pool: &sqlx::SqlitePool,
    roster_id: i64,
    now: i64,
    limit: i64,
) -> DbResult<Vec<Event>> {
    Ok(select_event!("WHERE e.roster_id = ? AND e.starts_at + e.duration_min * 60000 >= ? ORDER BY e.starts_at LIMIT ?", roster_id, now, limit)
        .fetch_all(pool)
        .await?)
}

/// Eventos próximos donde el usuario tiene algo que ver: un pj suyo es miembro del roster,
/// está apuntado o está convocado.
pub async fn upcoming_for_user(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    now: i64,
    limit: i64,
) -> DbResult<Vec<Event>> {
    Ok(select_event!(
        "WHERE e.starts_at + e.duration_min * 60000 >= ?1 AND (
            EXISTS (SELECT 1 FROM roster_member m JOIN game_character c ON c.id = m.character_id
                    WHERE m.roster_id = e.roster_id AND m.left_at IS NULL AND c.user_id = ?2 AND c.claim_status = 'approved')
         OR EXISTS (SELECT 1 FROM signup s JOIN game_character c ON c.id = s.character_id
                    WHERE s.event_id = e.id AND s.withdrawn_at IS NULL AND c.user_id = ?2)
         OR EXISTS (SELECT 1 FROM lineup_slot l JOIN game_character c ON c.id = l.character_id
                    WHERE l.event_id = e.id AND l.removed_at IS NULL AND c.user_id = ?2))
         ORDER BY e.starts_at LIMIT ?3",
        now,
        user_id,
        limit
    )
    .fetch_all(pool)
    .await?)
}

pub async fn series_for_roster(pool: &sqlx::SqlitePool, roster_id: i64) -> DbResult<Vec<Series>> {
    Ok(sqlx::query_as!(
        Series,
        r#"SELECT s.id AS "id!", s.roster_id, s.instance_id, i.name AS "instance_name: String", s.title, s.weekday,
                  s.local_time, s.duration_min, s.starts_on, s.ends_on, s.archived_at
           FROM event_series s LEFT JOIN instance i ON i.id = s.instance_id
           WHERE s.roster_id = ? AND s.archived_at IS NULL ORDER BY s.weekday, s.local_time"#,
        roster_id
    )
    .fetch_all(pool)
    .await?)
}

/// Datos de una serie nueva.
#[derive(Debug, Clone)]
pub struct SeriesInput {
    pub roster_id: i64,
    pub instance_id: Option<i64>,
    pub title: Option<String>,
    pub weekday: u8,
    pub local_time: String,
    pub duration_min: i64,
    pub starts_on: String,
    pub ends_on: Option<String>,
}

fn clean_title(t: Option<String>) -> DbResult<Option<String>> {
    let t = t.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    if t.as_ref().is_some_and(|t| t.chars().count() > 80) {
        return Err(DomainError::TooLong {
            field: "title",
            max: 80,
        }
        .into());
    }
    Ok(t)
}

fn check_duration(d: i64) -> DbResult<()> {
    if !(15..=24 * 60).contains(&d) {
        return Err(DomainError::InvalidValue {
            field: "duration_min",
            value: d.to_string(),
        }
        .into());
    }
    Ok(())
}

async fn roster_open(tx: &mut Tx<'_>, roster_id: i64) -> DbResult<()> {
    let archived = sqlx::query_scalar!("SELECT archived_at FROM roster WHERE id = ?", roster_id)
        .fetch_optional(&mut *tx.tx)
        .await?
        .ok_or(DomainError::NotFound)?;
    if archived.is_some() {
        return Err(DomainError::RosterArchived.into());
    }
    Ok(())
}

/// Crea una serie y genera sus eventos de las próximas semanas.
pub async fn create_series(
    tx: &mut Tx<'_>,
    input: SeriesInput,
    tz_name: &str,
    weeks: u32,
) -> DbResult<i64> {
    roster_open(tx, input.roster_id).await?;
    let rule = SeriesRule {
        weekday: input.weekday,
        local_time: schedule::parse_local_time(&input.local_time)?,
        starts_on: schedule::parse_date(&input.starts_on)?,
        ends_on: input
            .ends_on
            .as_deref()
            .map(schedule::parse_date)
            .transpose()?,
    };
    rule.validate()?;
    check_duration(input.duration_min)?;
    let title = clean_title(input.title)?;
    let local_time = format!(
        "{:02}:{:02}",
        rule.local_time.hour(),
        rule.local_time.minute()
    );
    let weekday = i64::from(input.weekday);
    let created_by = tx.actor.user_id();
    let now = tx.now;
    let starts_on = rule.starts_on.to_string();
    let ends_on = rule.ends_on.map(|d| d.to_string());
    let id = sqlx::query_scalar!(
        r#"INSERT INTO event_series (roster_id, instance_id, title, weekday, local_time, duration_min, starts_on, ends_on, created_by, created_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        input.roster_id,
        input.instance_id,
        title,
        weekday,
        local_time,
        input.duration_min,
        starts_on,
        ends_on,
        created_by,
        now
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    audit::record(tx, "series.create", "series", id, None, Some(&json!({
        "roster_id": input.roster_id, "instance_id": input.instance_id, "title": title, "weekday": weekday,
        "local_time": local_time, "duration_min": input.duration_min, "starts_on": starts_on, "ends_on": ends_on })))
        .await?;
    materialize_series(tx, id, tz_name, weeks).await?;
    tx.pending.touch(Change::Roster(input.roster_id));
    Ok(id)
}

/// Archiva una serie y cancela sus eventos futuros sin tocar.
pub async fn archive_series(tx: &mut Tx<'_>, series_id: i64) -> DbResult<i64> {
    let now = tx.now;
    let roster_id = sqlx::query_scalar!(
        "SELECT roster_id FROM event_series WHERE id = ? AND archived_at IS NULL",
        series_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    sqlx::query!(
        "UPDATE event_series SET archived_at = ? WHERE id = ?",
        now,
        series_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let cancelled = sqlx::query_scalar!(
        r#"UPDATE raid_event SET status = 'cancelled', updated_at = ?1
           WHERE series_id = ?2 AND status = 'scheduled' AND starts_at > ?1 RETURNING id AS "id!""#,
        now,
        series_id
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "series.archive",
        "series",
        series_id,
        None,
        Some(&json!({ "roster_id": roster_id, "archived_at": now, "cancelled_events": cancelled })),
    )
    .await?;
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
    Ok(roster_id)
}

/// Genera los eventos de una serie desde hoy hasta `weeks` semanas. `ON CONFLICT DO NOTHING`:
/// una ocurrencia editada o cancelada no se regenera.
pub async fn materialize_series(
    tx: &mut Tx<'_>,
    series_id: i64,
    tz_name: &str,
    weeks: u32,
) -> DbResult<Vec<i64>> {
    let tz = schedule::timezone(tz_name)?;
    let s = sqlx::query!(
        "SELECT roster_id, instance_id, title, weekday, local_time, duration_min, starts_on, ends_on, created_by
         FROM event_series WHERE id = ? AND archived_at IS NULL",
        series_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    let Some(s) = s else { return Ok(Vec::new()) };
    let rule = SeriesRule {
        weekday: s.weekday as u8,
        local_time: schedule::parse_local_time(&s.local_time)?,
        starts_on: schedule::parse_date(&s.starts_on)?,
        ends_on: s.ends_on.as_deref().map(schedule::parse_date).transpose()?,
    };
    let today = schedule::local_date(tx.now, &tz)?;
    let until = today
        .checked_add((i64::from(weeks) * 7).days())
        .map_err(|_| DomainError::InvalidDateTime)?;
    let mut created = Vec::new();
    for occ in schedule::occurrences(&rule, &tz, today, until)? {
        if occ.starts_at < tx.now {
            continue;
        }
        let date = occ.date.to_string();
        let now = tx.now;
        let id = sqlx::query_scalar!(
            r#"INSERT INTO raid_event (roster_id, series_id, occurrence_date, instance_id, title, starts_at, duration_min,
                                       created_by, created_at, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
               ON CONFLICT (series_id, occurrence_date) DO NOTHING RETURNING id AS "id!""#,
            s.roster_id,
            series_id,
            date,
            s.instance_id,
            s.title,
            occ.starts_at,
            s.duration_min,
            s.created_by,
            now,
            now
        )
        .fetch_optional(&mut *tx.tx)
        .await?;
        if let Some(id) = id {
            audit::record(tx, "event.generate", "raid_event", id, None, Some(&json!({ "roster_id": s.roster_id, "series_id": series_id, "occurrence_date": date, "starts_at": occ.starts_at })))
                .await?;
            outbox::emit(
                tx,
                "event.created",
                &json!({ "event_id": id, "roster_id": s.roster_id }),
            )
            .await?;
            created.push(id);
        }
    }
    if !created.is_empty() {
        tx.pending.touch(Change::Roster(s.roster_id));
    }
    Ok(created)
}

/// Genera los eventos de todas las series activas (tarea diaria y al arrancar).
pub async fn materialize_all(tx: &mut Tx<'_>, tz_name: &str, weeks: u32) -> DbResult<usize> {
    let ids = sqlx::query_scalar!(
        r#"SELECT s.id AS "id!" FROM event_series s JOIN roster r ON r.id = s.roster_id
           WHERE s.archived_at IS NULL AND r.archived_at IS NULL"#
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    let mut n = 0;
    for id in ids {
        n += materialize_series(tx, id, tz_name, weeks).await?.len();
    }
    Ok(n)
}

/// Datos de un evento suelto o de la edición de uno.
#[derive(Debug, Clone)]
pub struct EventInput {
    pub instance_id: Option<i64>,
    pub title: Option<String>,
    pub starts_at: i64,
    pub duration_min: i64,
    pub notes: Option<String>,
}

fn clean_notes(n: Option<String>) -> DbResult<Option<String>> {
    let n = n.map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    if n.as_ref().is_some_and(|t| t.chars().count() > 2000) {
        return Err(DomainError::TooLong {
            field: "notes",
            max: 2000,
        }
        .into());
    }
    Ok(n)
}

pub async fn create_event(tx: &mut Tx<'_>, roster_id: i64, input: EventInput) -> DbResult<i64> {
    roster_open(tx, roster_id).await?;
    check_duration(input.duration_min)?;
    let title = clean_title(input.title)?;
    let notes = clean_notes(input.notes)?;
    let created_by = tx.actor.user_id();
    let now = tx.now;
    let id = sqlx::query_scalar!(
        r#"INSERT INTO raid_event (roster_id, instance_id, title, starts_at, duration_min, notes, created_by, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        roster_id,
        input.instance_id,
        title,
        input.starts_at,
        input.duration_min,
        notes,
        created_by,
        now,
        now
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    let e = get_tx(tx, id).await?;
    audit::record(tx, "event.create", "raid_event", id, None, Some(&json!(e))).await?;
    outbox::emit(
        tx,
        "event.created",
        &json!({ "event_id": id, "roster_id": roster_id }),
    )
    .await?;
    tx.pending.touch(Change::Roster(roster_id));
    Ok(id)
}

/// Edita o mueve una ocurrencia (no afecta a la serie).
pub async fn update_event(tx: &mut Tx<'_>, event_id: i64, input: EventInput) -> DbResult<()> {
    let before = get_tx(tx, event_id).await?;
    if !before.is_open() {
        return Err(DomainError::EventClosed.into());
    }
    check_duration(input.duration_min)?;
    let title = clean_title(input.title)?;
    let notes = clean_notes(input.notes)?;
    let now = tx.now;
    // Si se mueve, los avisos de "empieza pronto" vuelven a emitirse.
    let moved = before.starts_at != input.starts_at;
    sqlx::query!(
        "UPDATE raid_event SET instance_id = ?, title = ?, starts_at = ?, duration_min = ?, notes = ?, updated_at = ?,
                starting_soon_sent_at = CASE WHEN ? THEN NULL ELSE starting_soon_sent_at END
         WHERE id = ?",
        input.instance_id,
        title,
        input.starts_at,
        input.duration_min,
        notes,
        now,
        moved,
        event_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = get_tx(tx, event_id).await?;
    audit::record(
        tx,
        "event.update",
        "raid_event",
        event_id,
        Some(&json!(before)),
        Some(&json!(after)),
    )
    .await?;
    outbox::emit(
        tx,
        "event.updated",
        &json!({ "event_id": event_id, "roster_id": after.roster_id }),
    )
    .await?;
    if moved {
        notify_participants(tx, event_id, "notif-event-moved", &after).await?;
    }
    tx.pending.touch(Change::Event(event_id));
    tx.pending.touch(Change::Roster(after.roster_id));
    Ok(())
}

pub async fn cancel_event(tx: &mut Tx<'_>, event_id: i64) -> DbResult<()> {
    let before = get_tx(tx, event_id).await?;
    if !before.is_open() {
        return Err(DomainError::EventClosed.into());
    }
    let now = tx.now;
    sqlx::query!(
        "UPDATE raid_event SET status = 'cancelled', updated_at = ? WHERE id = ?",
        now,
        event_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "event.cancel",
        "raid_event",
        event_id,
        Some(&json!({ "status": before.status, "roster_id": before.roster_id })),
        Some(&json!({ "status": "cancelled", "roster_id": before.roster_id })),
    )
    .await?;
    outbox::emit(
        tx,
        "event.cancelled",
        &json!({ "event_id": event_id, "roster_id": before.roster_id }),
    )
    .await?;
    notify_participants(tx, event_id, "notif-event-cancelled", &before).await?;
    tx.pending.touch(Change::Event(event_id));
    tx.pending.touch(Change::Roster(before.roster_id));
    Ok(())
}

/// Avisa a los usuarios apuntados o convocados.
async fn notify_participants(
    tx: &mut Tx<'_>,
    event_id: i64,
    kind: &str,
    e: &Event,
) -> DbResult<()> {
    let users = sqlx::query_scalar!(
        r#"SELECT DISTINCT c.user_id AS "user_id!" FROM game_character c
           WHERE c.user_id IS NOT NULL AND c.claim_status = 'approved' AND (
             c.id IN (SELECT character_id FROM signup WHERE event_id = ?1 AND withdrawn_at IS NULL AND status <> 'no')
             OR c.id IN (SELECT character_id FROM lineup_slot WHERE event_id = ?1 AND removed_at IS NULL))"#,
        event_id
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    let params = json!({ "roster": e.roster_name, "starts_at": e.starts_at });
    let link = format!("/events/{event_id}");
    for u in users {
        notifications::notify(tx, u, kind, &params, Some(&link)).await?;
    }
    Ok(())
}

/// Emite `event.starting_soon` y `event.finished` (una sola vez cada uno). Devuelve cuántos.
pub async fn tick(tx: &mut Tx<'_>, starting_soon_minutes: i64) -> DbResult<usize> {
    let now = tx.now;
    let soon_limit = now + starting_soon_minutes * 60_000;
    let soon = sqlx::query!(
        r#"UPDATE raid_event SET starting_soon_sent_at = ?1
           WHERE status = 'scheduled' AND starting_soon_sent_at IS NULL AND starts_at <= ?2 AND starts_at > ?1
           RETURNING id AS "id!", roster_id, starts_at"#,
        now,
        soon_limit
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    let finished = sqlx::query!(
        r#"UPDATE raid_event SET status = 'done', finished_sent_at = ?1, updated_at = ?1
           WHERE status = 'scheduled' AND finished_sent_at IS NULL AND starts_at + duration_min * 60000 <= ?1
           RETURNING id AS "id!", roster_id"#,
        now
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    let n = soon.len() + finished.len();
    for e in soon {
        let minutes = (e.starts_at - now).div_euclid(60_000);
        outbox::emit(
            tx,
            "event.starting_soon",
            &json!({ "event_id": e.id, "roster_id": e.roster_id, "minutes": minutes }),
        )
        .await?;
        tx.pending.touch(Change::Event(e.id));
    }
    for e in finished {
        audit::record(
            tx,
            "event.finish",
            "raid_event",
            e.id,
            Some(&json!({ "status": "scheduled", "roster_id": e.roster_id })),
            Some(&json!({ "status": "done", "roster_id": e.roster_id })),
        )
        .await?;
        outbox::emit(
            tx,
            "event.finished",
            &json!({ "event_id": e.id, "roster_id": e.roster_id }),
        )
        .await?;
        tx.pending.touch(Change::Event(e.id));
    }
    Ok(n)
}
