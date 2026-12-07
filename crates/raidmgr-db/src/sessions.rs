//! Sesiones web. La cookie lleva un token aleatorio de 32 bytes; en la BD solo su SHA-256.

use rand::RngExt as _;
use sha2::{Digest, Sha256};

use crate::DbResult;

/// Sesión válida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    pub user_id: i64,
    pub view_as_user_id: Option<i64>,
    pub expires_at: i64,
}

/// SHA-256 en hex de un token (lo que se guarda en la BD en lugar del token).
pub fn hash(token: &str) -> String {
    hex::encode(Sha256::digest(token.as_bytes()))
}

/// Token aleatorio de 32 bytes en hex.
pub fn new_token() -> String {
    let bytes: [u8; 32] = rand::rng().random();
    hex::encode(bytes)
}

/// Crea una sesión y devuelve el token para la cookie.
pub async fn create(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    now: i64,
    ttl_ms: i64,
) -> DbResult<String> {
    let token = new_token();
    let h = hash(&token);
    let expires = now + ttl_ms;
    sqlx::query!(
        "INSERT INTO user_session (token_hash, user_id, created_at, expires_at, last_seen_at) VALUES (?, ?, ?, ?, ?)",
        h,
        user_id,
        now,
        expires,
        now
    )
    .execute(pool)
    .await?;
    Ok(token)
}

/// Busca la sesión del token (si no ha caducado y el usuario está activo).
pub async fn get(pool: &sqlx::SqlitePool, token: &str, now: i64) -> DbResult<Option<Session>> {
    let h = hash(token);
    Ok(sqlx::query_as!(
        Session,
        "SELECT s.user_id, s.view_as_user_id, s.expires_at FROM user_session s
         JOIN app_user u ON u.id = s.user_id
         WHERE s.token_hash = ? AND s.expires_at > ? AND u.anonymized_at IS NULL AND u.status = 'active'",
        h,
        now
    )
    .fetch_optional(pool)
    .await?)
}

pub async fn delete(pool: &sqlx::SqlitePool, token: &str) -> DbResult<()> {
    let h = hash(token);
    sqlx::query!("DELETE FROM user_session WHERE token_hash = ?", h)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn set_view_as(
    pool: &sqlx::SqlitePool,
    token: &str,
    view_as: Option<i64>,
) -> DbResult<()> {
    let h = hash(token);
    sqlx::query!(
        "UPDATE user_session SET view_as_user_id = ? WHERE token_hash = ?",
        view_as,
        h
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn purge_expired(pool: &sqlx::SqlitePool, now: i64) -> DbResult<u64> {
    Ok(
        sqlx::query!("DELETE FROM user_session WHERE expires_at <= ?", now)
            .execute(pool)
            .await?
            .rows_affected(),
    )
}
