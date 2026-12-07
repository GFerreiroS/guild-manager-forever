//! Outbox: los eventos del core se escriben en la misma transacción que el cambio.

use serde::Serialize;
use serde_json::Value;

use crate::{DbResult, Tx};

/// Emite un evento del core (o de un plugin, si el actor es un plugin).
pub async fn emit(tx: &mut Tx<'_>, kind: &str, payload: &Value) -> DbResult<()> {
    let uid = ulid::Ulid::generate().to_string();
    let payload = payload.to_string();
    let origin = tx.actor.plugin_id().map(str::to_owned);
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO outbox_event (uid, kind, payload_json, origin_plugin_id, created_at) VALUES (?, ?, ?, ?, ?)",
        uid,
        kind,
        payload,
        origin,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    tx.pending.outbox = true;
    Ok(())
}

/// Evento pendiente de repartir.
#[derive(Debug, Clone, Serialize)]
pub struct OutboxEvent {
    pub id: i64,
    pub uid: String,
    pub kind: String,
    pub payload_json: String,
    pub origin_plugin_id: Option<String>,
    pub created_at: i64,
}

/// Eventos aún no repartidos (en orden).
pub async fn undispatched(pool: &sqlx::SqlitePool, limit: i64) -> DbResult<Vec<OutboxEvent>> {
    Ok(sqlx::query_as!(
        OutboxEvent,
        r#"SELECT id AS "id!", uid, kind, payload_json, origin_plugin_id, created_at
           FROM outbox_event WHERE dispatched_at IS NULL ORDER BY id LIMIT ?"#,
        limit
    )
    .fetch_all(pool)
    .await?)
}

/// Marca un evento como repartido y crea una entrega por plugin suscrito.
pub async fn dispatch(
    pool: &sqlx::SqlitePool,
    event_id: i64,
    plugin_ids: &[String],
    now: i64,
) -> DbResult<()> {
    let mut tx = pool.begin().await?;
    for p in plugin_ids {
        sqlx::query!(
            "INSERT INTO event_delivery (event_id, plugin_id, next_attempt_at) VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
            event_id,
            p,
            now
        )
        .execute(&mut *tx)
        .await?;
    }
    sqlx::query!(
        "UPDATE outbox_event SET dispatched_at = ? WHERE id = ?",
        now,
        event_id
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

/// Entrega pendiente.
#[derive(Debug, Clone)]
pub struct Delivery {
    pub event: OutboxEvent,
    pub plugin_id: String,
    pub attempts: i64,
}

/// Entregas cuyo próximo intento ya ha llegado.
pub async fn due_deliveries(
    pool: &sqlx::SqlitePool,
    now: i64,
    limit: i64,
) -> DbResult<Vec<Delivery>> {
    let rows = sqlx::query!(
        r#"SELECT e.id AS "id!", e.uid, e.kind, e.payload_json, e.origin_plugin_id, e.created_at,
                  d.plugin_id, d.attempts
           FROM event_delivery d JOIN outbox_event e ON e.id = d.event_id
           WHERE d.delivered_at IS NULL AND d.next_attempt_at <= ?
           ORDER BY d.next_attempt_at, e.id LIMIT ?"#,
        now,
        limit
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| Delivery {
            event: OutboxEvent {
                id: r.id,
                uid: r.uid,
                kind: r.kind,
                payload_json: r.payload_json,
                origin_plugin_id: r.origin_plugin_id,
                created_at: r.created_at,
            },
            plugin_id: r.plugin_id,
            attempts: r.attempts,
        })
        .collect())
}

/// Resultado de un intento de entrega.
pub async fn mark_delivery(
    pool: &sqlx::SqlitePool,
    event_id: i64,
    plugin_id: &str,
    ok: bool,
    error: Option<&str>,
    now: i64,
) -> DbResult<()> {
    if ok {
        sqlx::query!(
            "UPDATE event_delivery SET delivered_at = ?, attempts = attempts + 1, last_error = NULL
             WHERE event_id = ? AND plugin_id = ?",
            now,
            event_id,
            plugin_id
        )
        .execute(pool)
        .await?;
    } else {
        // Backoff exponencial: 30 s, 1 min, 2 min… hasta 6 h.
        let row = sqlx::query!(
            "SELECT attempts FROM event_delivery WHERE event_id = ? AND plugin_id = ?",
            event_id,
            plugin_id
        )
        .fetch_one(pool)
        .await?;
        let shift = row.attempts.clamp(0, 10) as u32;
        let delay = (30_000i64 << shift).min(6 * 3_600_000);
        let next = now + delay;
        sqlx::query!(
            "UPDATE event_delivery SET attempts = attempts + 1, last_error = ?, next_attempt_at = ?
             WHERE event_id = ? AND plugin_id = ?",
            error,
            next,
            event_id,
            plugin_id
        )
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Limpia lo entregado hace más de `retention_ms` (Q14: 30 días).
pub async fn purge_delivered(
    pool: &sqlx::SqlitePool,
    now: i64,
    retention_ms: i64,
) -> DbResult<u64> {
    let cutoff = now - retention_ms;
    let mut tx = pool.begin().await?;
    sqlx::query!(
        "DELETE FROM event_delivery WHERE delivered_at IS NOT NULL AND delivered_at < ?",
        cutoff
    )
    .execute(&mut *tx)
    .await?;
    let r = sqlx::query!(
        "DELETE FROM outbox_event WHERE dispatched_at IS NOT NULL AND created_at < ?
           AND NOT EXISTS (SELECT 1 FROM event_delivery d WHERE d.event_id = outbox_event.id)",
        cutoff
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(r.rows_affected())
}
