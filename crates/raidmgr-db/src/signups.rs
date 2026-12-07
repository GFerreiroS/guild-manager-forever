//! Sign-ups y voluntarios.

use raidmgr_domain::signup::{self, SignupContext, SignupInput};
use raidmgr_domain::{DomainError, RoleSet};
use serde::Serialize;
use serde_json::json;

use crate::{Change, DbResult, Tx, audit, events, instances, outbox};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Signup {
    pub event_id: i64,
    pub character_id: i64,
    pub name: String,
    pub surname: String,
    pub class_id: Option<i64>,
    pub user_id: Option<i64>,
    pub kind: String,
    pub status: String,
    pub role: Option<String>,
    pub comment: Option<String>,
    pub updated_at: i64,
}

impl Signup {
    pub fn display(&self) -> String {
        format!("{} {}", self.name, self.surname)
    }
}

pub async fn for_event(pool: &sqlx::SqlitePool, event_id: i64) -> DbResult<Vec<Signup>> {
    Ok(sqlx::query_as!(
        Signup,
        "SELECT s.event_id, s.character_id, c.name, c.surname, c.class_id, c.user_id, s.kind, s.status, s.role, s.comment, s.updated_at
         FROM signup s JOIN game_character c ON c.id = s.character_id
         WHERE s.event_id = ? AND s.withdrawn_at IS NULL
         ORDER BY s.kind, s.status, s.role, c.name",
        event_id
    )
    .fetch_all(pool)
    .await?)
}

/// Apunta (o cambia la respuesta de) un pj del usuario.
///
/// Comprueba que el pj es del usuario y está reclamado, que el evento está abierto, que el rol
/// es posible en ese roster (miembros) y, para voluntarios, que no tiene lockout.
pub async fn set(
    tx: &mut Tx<'_>,
    user_id: i64,
    event_id: i64,
    character_id: i64,
    input: SignupInput,
) -> DbResult<()> {
    let event = events::get_tx(tx, event_id).await?;
    let ch = sqlx::query!(
        "SELECT user_id, claim_status, in_guild FROM game_character WHERE id = ?",
        character_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    if ch.user_id != Some(user_id) {
        return Err(DomainError::NotYourCharacter.into());
    }
    let member = sqlx::query!(
        r#"SELECT can_tank AS "t: bool", can_heal AS "h: bool", can_dps AS "d: bool" FROM roster_member
           WHERE roster_id = ? AND character_id = ? AND left_at IS NULL"#,
        event.roster_id,
        character_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .map(|m| RoleSet { tank: m.t, heal: m.h, dps: m.d });
    // El lockout solo importa a los voluntarios (se comprueba al ofrecerse).
    let has_lockout = match (member, event.instance_id) {
        (None, Some(instance)) => instances::locked_in_tx(tx, instance, character_id).await?,
        _ => false,
    };
    let valid = signup::validate(
        &input,
        SignupContext {
            claimed: ch.claim_status == "approved",
            in_guild: ch.in_guild != 0,
            event_open: event.is_open() && event.starts_at + event.duration_min * 60_000 > tx.now,
            member_roles: member,
            has_lockout,
        },
    )?;
    let before = sqlx::query!(
        "SELECT kind, status, role, comment, withdrawn_at FROM signup WHERE event_id = ? AND character_id = ?",
        event_id,
        character_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    let (kind, status, role) = (
        valid.kind.as_str(),
        valid.status.as_str(),
        valid.role.map(raidmgr_domain::Role::as_str),
    );
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO signup (event_id, character_id, kind, status, role, comment, created_at, updated_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (event_id, character_id) DO UPDATE SET kind = excluded.kind, status = excluded.status,
           role = excluded.role, comment = excluded.comment, updated_at = excluded.updated_at, withdrawn_at = NULL",
        event_id,
        character_id,
        kind,
        status,
        role,
        valid.comment,
        now,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    let before = before.map(|b| json!({ "roster_id": event.roster_id, "kind": b.kind, "status": b.status, "role": b.role, "comment": b.comment, "withdrawn_at": b.withdrawn_at }));
    let after = json!({ "roster_id": event.roster_id, "event_id": event_id, "character_id": character_id, "kind": kind, "status": status, "role": role, "comment": valid.comment });
    audit::record(
        tx,
        "signup.set",
        "signup",
        format!("{event_id}:{character_id}"),
        before.as_ref(),
        Some(&after),
    )
    .await?;
    outbox::emit(tx, "signup.changed", &json!({ "event_id": event_id, "character_id": character_id, "status": status, "kind": kind, "role": role })).await?;
    tx.pending.touch(Change::Event(event_id));
    Ok(())
}

/// Ids de los pjs con lockout entre los voluntarios de un evento.
pub async fn locked_volunteers(
    pool: &sqlx::SqlitePool,
    event: &events::Event,
    now: i64,
) -> DbResult<Vec<i64>> {
    match event.instance_id {
        Some(i) => instances::locked_characters(pool, i, now).await,
        None => Ok(Vec::new()),
    }
}

/// Apuntados (sí / tarde) por evento y rol entre dos instantes, para el calendario.
pub async fn role_counts(
    pool: &sqlx::SqlitePool,
    from: i64,
    to: i64,
) -> DbResult<Vec<(i64, String, i64)>> {
    let rows = sqlx::query!(
        r#"SELECT s.event_id, s.role AS "role!", COUNT(*) AS "n!: i64" FROM signup s JOIN raid_event e ON e.id = s.event_id
           WHERE e.starts_at >= ? AND e.starts_at < ? AND s.withdrawn_at IS NULL AND s.status IN ('yes', 'late')
             AND s.role IS NOT NULL
           GROUP BY s.event_id, s.role"#,
        from,
        to
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.event_id, r.role, r.n))
        .collect())
}
