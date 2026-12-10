//! Enlaces de un solo uso para poner una contraseña nueva (D-98).
//!
//! Los pide el propio usuario ("he olvidado la contraseña", llegan por correo a través de un
//! plugin con `write:email`) o los crea un oficial para alguien sin correo. En la BD solo se
//! guarda el SHA-256; crear uno nuevo anula los anteriores de esa persona; al usarlo se cierran
//! todas sus sesiones.

use raidmgr_domain::DomainError;
use serde_json::json;

use crate::sessions::{hash, new_token};
use crate::{DbResult, Tx, audit};

/// Validez del enlace que llega por correo.
pub const EMAIL_TTL_MS: i64 = 60 * 60 * 1000;
/// Validez del enlace que crea un oficial (se lo pasa a mano, puede tardar más en usarlo).
pub const OFFICER_TTL_MS: i64 = 24 * 60 * 60 * 1000;

/// Crea un enlace para `user_id` y devuelve el token (va en la URL, nunca en la BD).
/// `created_by`: el oficial que lo crea, o `None` si lo pidió el propio usuario.
pub async fn create(
    tx: &mut Tx<'_>,
    user_id: i64,
    created_by: Option<i64>,
    ttl_ms: i64,
) -> DbResult<String> {
    let now = tx.now;
    sqlx::query!(
        "UPDATE password_reset SET used_at = ? WHERE user_id = ? AND used_at IS NULL",
        now,
        user_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let token = new_token();
    let h = hash(&token);
    let expires = now + ttl_ms;
    sqlx::query!(
        "INSERT INTO password_reset (token_hash, user_id, created_by, created_at, expires_at)
         VALUES (?, ?, ?, ?, ?)",
        h,
        user_id,
        created_by,
        now,
        expires
    )
    .execute(&mut *tx.tx)
    .await?;
    let by = if created_by.is_some() {
        "officer"
    } else {
        "email"
    };
    audit::record(
        tx,
        "user.password_reset_link",
        "app_user",
        user_id,
        None,
        Some(&json!({ "by": by, "expires_at": expires })),
    )
    .await?;
    Ok(token)
}

/// ¿Para quién es este enlace, si sigue valiendo? (sin gastarlo: para enseñar el formulario).
pub async fn peek(pool: &sqlx::SqlitePool, token: &str, now: i64) -> DbResult<Option<i64>> {
    let h = hash(token);
    Ok(sqlx::query_scalar!(
        "SELECT r.user_id FROM password_reset r JOIN app_user u ON u.id = r.user_id
         WHERE r.token_hash = ? AND r.used_at IS NULL AND r.expires_at > ?
           AND u.anonymized_at IS NULL AND u.status = 'active'",
        h,
        now
    )
    .fetch_optional(pool)
    .await?)
}

/// Gasta el enlace y devuelve el usuario. Caducado, usado o de una cuenta inactiva: error.
pub async fn consume(tx: &mut Tx<'_>, token: &str) -> DbResult<i64> {
    let now = tx.now;
    let h = hash(token);
    let user_id = sqlx::query_scalar!(
        "UPDATE password_reset SET used_at = ?
         WHERE token_hash = ? AND used_at IS NULL AND expires_at > ?
           AND user_id IN (SELECT id FROM app_user WHERE anonymized_at IS NULL AND status = 'active')
         RETURNING user_id",
        now,
        h,
        now
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    user_id.ok_or_else(|| DomainError::ResetLinkExpired.into())
}

/// Borra los enlaces creados antes de `before` (limpieza diaria).
pub async fn prune(pool: &sqlx::SqlitePool, before: i64) -> DbResult<u64> {
    Ok(
        sqlx::query!("DELETE FROM password_reset WHERE created_at < ?", before)
            .execute(pool)
            .await?
            .rows_affected(),
    )
}
