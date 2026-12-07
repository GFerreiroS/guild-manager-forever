//! Bandeja de avisos dentro de la web. El texto es una clave de Fluent con parámetros.

use serde::Serialize;
use serde_json::{Value, json};

use crate::{Change, DbResult, Tx, outbox};

#[derive(Debug, Clone, Serialize)]
pub struct Notification {
    pub id: i64,
    pub kind: String,
    pub params_json: String,
    pub link: Option<String>,
    pub created_at: i64,
    pub read_at: Option<i64>,
}

/// Crea un aviso y emite `notification.created` para que los plugins (Discord…) lo reenvíen.
pub async fn notify(
    tx: &mut Tx<'_>,
    user_id: i64,
    kind: &str,
    params: &Value,
    link: Option<&str>,
) -> DbResult<()> {
    let p = params.to_string();
    let now = tx.now;
    let id = sqlx::query_scalar!(
        r#"INSERT INTO notification (user_id, kind, params_json, link, created_at) VALUES (?, ?, ?, ?, ?)
           RETURNING id AS "id!""#,
        user_id,
        kind,
        p,
        link,
        now
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    outbox::emit(tx, "notification.created", &json!({ "notification_id": id, "user_id": user_id, "kind": kind, "params": params, "link": link }))
        .await?;
    tx.pending.touch(Change::User(user_id));
    Ok(())
}

/// Avisa a todos los usuarios con un pj de rango GM (p. ej. roster sin RL).
pub async fn notify_gms(
    tx: &mut Tx<'_>,
    kind: &str,
    params: &Value,
    link: Option<&str>,
) -> DbResult<()> {
    let users = sqlx::query_scalar!(
        r#"SELECT DISTINCT c.user_id AS "user_id!" FROM game_character c
           JOIN guild_rank r ON r.rank_index = c.guild_rank_index
           WHERE r.app_role = 'gm' AND c.claim_status = 'approved' AND c.in_guild = 1 AND c.user_id IS NOT NULL"#
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    for u in users {
        notify(tx, u, kind, params, link).await?;
    }
    Ok(())
}

pub async fn list(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    limit: i64,
) -> DbResult<Vec<Notification>> {
    Ok(sqlx::query_as!(
        Notification,
        "SELECT id, kind, params_json, link, created_at, read_at FROM notification
         WHERE user_id = ? ORDER BY id DESC LIMIT ?",
        user_id,
        limit
    )
    .fetch_all(pool)
    .await?)
}

pub async fn unread_count(pool: &sqlx::SqlitePool, user_id: i64) -> DbResult<i64> {
    Ok(sqlx::query_scalar!(
        "SELECT COUNT(*) FROM notification WHERE user_id = ? AND read_at IS NULL",
        user_id
    )
    .fetch_one(pool)
    .await?)
}

/// Marca como leídos (uno o todos). Leer un aviso no se audita: no cambia el dominio.
pub async fn mark_read(tx: &mut Tx<'_>, user_id: i64, id: Option<i64>) -> DbResult<()> {
    let now = tx.now;
    sqlx::query!(
        "UPDATE notification SET read_at = ? WHERE user_id = ? AND read_at IS NULL AND (?3 IS NULL OR id = ?3)",
        now,
        user_id,
        id
    )
    .execute(&mut *tx.tx)
    .await?;
    tx.pending.touch(Change::User(user_id));
    Ok(())
}
