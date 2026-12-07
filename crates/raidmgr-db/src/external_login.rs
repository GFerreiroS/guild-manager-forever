//! Logins con una cuenta externa aportados por un plugin con la capacidad `identity`.
//!
//! 1. La web abre el intento (`start`): guarda el hash de un `state` aleatorio, lo pone en una
//!    cookie del navegador y manda al navegador al hook del plugin con ese `state`.
//! 2. El plugin hace su OAuth (o lo que sea) y, con la cuenta ya verificada, llama a
//!    `identity.complete-login(state, cuenta)`. El host llama a `complete`, que devuelve un token
//!    de un solo uso para `/auth/external/finish`.
//! 3. La web consume el intento (`take`) solo si el navegador trae la cookie con el mismo `state`:
//!    así nadie puede colar su cuenta externa en el navegador de otro.

use raidmgr_domain::DomainError;

use crate::DbResult;
use crate::sessions::{hash, new_token};

/// Lo que confirmó el plugin.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Completed {
    pub provider: String,
    pub link_user_id: Option<i64>,
    pub account_id: String,
    pub display_name: Option<String>,
}

/// Abre un intento y devuelve el `state` (para la cookie y para el plugin).
pub async fn start(
    pool: &sqlx::SqlitePool,
    provider: &str,
    link_user_id: Option<i64>,
    now: i64,
    ttl_ms: i64,
) -> DbResult<String> {
    let state = new_token();
    let h = hash(&state);
    let expires = now + ttl_ms;
    sqlx::query!(
        "INSERT INTO external_login (state_hash, provider, link_user_id, created_at, expires_at) VALUES (?, ?, ?, ?, ?)",
        h,
        provider,
        link_user_id,
        now,
        expires
    )
    .execute(pool)
    .await?;
    Ok(state)
}

/// El plugin confirma la cuenta. Devuelve el token de un solo uso para terminar en la web.
/// Solo vale para un intento abierto por ese mismo plugin, sin completar y sin caducar.
pub async fn complete(
    pool: &sqlx::SqlitePool,
    provider: &str,
    state: &str,
    account_id: &str,
    display_name: Option<&str>,
    now: i64,
) -> DbResult<String> {
    if account_id.is_empty() || account_id.len() > 200 {
        return Err(DomainError::InvalidValue {
            field: "account_id",
            value: account_id.chars().take(40).collect(),
        }
        .into());
    }
    let display_name = display_name.map(|d| d.chars().take(100).collect::<String>());
    let token = new_token();
    let th = hash(&token);
    let sh = hash(state);
    let n = sqlx::query!(
        "UPDATE external_login SET account_id = ?, display_name = ?, completed_at = ?, finish_hash = ?
         WHERE state_hash = ? AND provider = ? AND completed_at IS NULL AND expires_at > ?",
        account_id,
        display_name,
        now,
        th,
        sh,
        provider,
        now
    )
    .execute(pool)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(DomainError::LoginExpired.into());
    }
    Ok(token)
}

/// Consume un intento completado. Exige el token de `/auth/external/finish` **y** el `state`
/// de la cookie del navegador que lo empezó.
pub async fn take(
    pool: &sqlx::SqlitePool,
    state: &str,
    finish_token: &str,
    now: i64,
) -> DbResult<Completed> {
    let sh = hash(state);
    let th = hash(finish_token);
    let row = sqlx::query!(
        r#"DELETE FROM external_login
           WHERE state_hash = ? AND finish_hash = ? AND expires_at > ? AND completed_at IS NOT NULL
           RETURNING provider AS "provider!", link_user_id, account_id AS "account_id!", display_name"#,
        sh,
        th,
        now
    )
    .fetch_optional(pool)
    .await?
    .ok_or(DomainError::LoginExpired)?;
    Ok(Completed {
        provider: row.provider,
        link_user_id: row.link_user_id,
        account_id: row.account_id,
        display_name: row.display_name,
    })
}

/// Borra los intentos caducados.
pub async fn cleanup(pool: &sqlx::SqlitePool, now: i64) -> DbResult<u64> {
    Ok(
        sqlx::query!("DELETE FROM external_login WHERE expires_at <= ?", now)
            .execute(pool)
            .await?
            .rows_affected(),
    )
}
