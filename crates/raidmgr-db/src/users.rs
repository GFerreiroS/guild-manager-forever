//! Usuarios: cuentas propias (nombre y contraseña), aprobación, cuentas externas vinculadas,
//! idioma, exportación y anonimización (RGPD).
//!
//! La contraseña llega ya cifrada (argon2id, lo hace la web); aquí nunca se ve en claro.

use raidmgr_domain::account::{normalize_email, username_key, validate_username};
use raidmgr_domain::{AccountStatus, DomainError, LOCALES};
use serde::Serialize;
use serde_json::json;

use crate::{DbResult, Tx, audit};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct User {
    pub id: i64,
    /// `None` solo si está anonimizado.
    pub username: Option<String>,
    pub status: String,
    pub locale: Option<String>,
    pub created_at: i64,
    pub last_login_at: Option<i64>,
    pub decided_at: Option<i64>,
    pub anonymized_at: Option<i64>,
}

impl User {
    pub fn display(&self) -> String {
        self.username
            .clone()
            .unwrap_or_else(|| format!("#{}", self.id))
    }

    pub fn is_active(&self) -> bool {
        self.status == AccountStatus::Active.as_str() && self.anonymized_at.is_none()
    }

    /// Clave del nombre (en minúsculas), para compararla con `security.developers`.
    pub fn username_key(&self) -> Option<String> {
        self.username.as_deref().map(username_key)
    }
}

/// Lo necesario para comprobar un login con contraseña.
#[derive(Debug, Clone)]
pub struct Credentials {
    pub user_id: i64,
    pub password_hash: Option<String>,
    pub status: String,
}

/// Cuenta externa vinculada (aportada por un plugin con la capacidad `identity`).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Identity {
    pub provider: String,
    pub account_id: String,
    pub display_name: Option<String>,
    pub created_at: i64,
    pub last_login_at: Option<i64>,
}

pub async fn get(pool: &sqlx::SqlitePool, id: i64) -> DbResult<Option<User>> {
    Ok(sqlx::query_as!(
        User,
        "SELECT id, username, status, locale, created_at, last_login_at, decided_at, anonymized_at
         FROM app_user WHERE id = ?",
        id
    )
    .fetch_optional(pool)
    .await?)
}

pub async fn by_username(pool: &sqlx::SqlitePool, username: &str) -> DbResult<Option<User>> {
    let key = username_key(username);
    Ok(sqlx::query_as!(
        User,
        "SELECT id, username, status, locale, created_at, last_login_at, decided_at, anonymized_at
         FROM app_user WHERE username_key = ?",
        key
    )
    .fetch_optional(pool)
    .await?)
}

/// Usuarios activos.
pub async fn list(pool: &sqlx::SqlitePool) -> DbResult<Vec<User>> {
    Ok(sqlx::query_as!(
        User,
        "SELECT id, username, status, locale, created_at, last_login_at, decided_at, anonymized_at
         FROM app_user WHERE anonymized_at IS NULL AND status = 'active'
         ORDER BY username COLLATE NOCASE"
    )
    .fetch_all(pool)
    .await?)
}

/// Registros pendientes de aprobación, los más antiguos primero.
pub async fn pending(pool: &sqlx::SqlitePool) -> DbResult<Vec<User>> {
    Ok(sqlx::query_as!(
        User,
        "SELECT id, username, status, locale, created_at, last_login_at, decided_at, anonymized_at
         FROM app_user WHERE anonymized_at IS NULL AND status = 'pending' ORDER BY created_at, id"
    )
    .fetch_all(pool)
    .await?)
}

pub async fn pending_count(pool: &sqlx::SqlitePool) -> DbResult<i64> {
    Ok(sqlx::query_scalar!(
        "SELECT COUNT(*) FROM app_user WHERE anonymized_at IS NULL AND status = 'pending'"
    )
    .fetch_one(pool)
    .await?)
}

pub async fn credentials(pool: &sqlx::SqlitePool, username: &str) -> DbResult<Option<Credentials>> {
    let key = username_key(username);
    Ok(sqlx::query_as!(
        Credentials,
        "SELECT id AS user_id, password_hash, status FROM app_user
         WHERE username_key = ? AND anonymized_at IS NULL",
        key
    )
    .fetch_optional(pool)
    .await?)
}

pub async fn password_hash(pool: &sqlx::SqlitePool, user_id: i64) -> DbResult<Option<String>> {
    Ok(
        sqlx::query_scalar!("SELECT password_hash FROM app_user WHERE id = ?", user_id)
            .fetch_optional(pool)
            .await?
            .flatten(),
    )
}

/// ¿Existe ya ese nombre (sin distinguir mayúsculas)?
pub async fn username_taken(pool: &sqlx::SqlitePool, username: &str) -> DbResult<bool> {
    let key = username_key(username);
    Ok(
        sqlx::query_scalar!("SELECT COUNT(*) FROM app_user WHERE username_key = ?", key)
            .fetch_one(pool)
            .await?
            > 0,
    )
}

/// Alta de una cuenta. `method` va a la auditoría (`password` o el id del plugin).
pub async fn register(
    tx: &mut Tx<'_>,
    username: &str,
    password_hash: Option<&str>,
    status: AccountStatus,
    method: &str,
) -> DbResult<User> {
    let username = username.trim();
    validate_username(username)?;
    let key = username_key(username);
    let taken = sqlx::query_scalar!("SELECT COUNT(*) FROM app_user WHERE username_key = ?", key)
        .fetch_one(&mut *tx.tx)
        .await?;
    if taken > 0 {
        return Err(DomainError::UsernameTaken.into());
    }
    let now = tx.now;
    let st = status.as_str();
    let decided = (status != AccountStatus::Pending).then_some(now);
    let id = sqlx::query_scalar!(
        r#"INSERT INTO app_user (username, username_key, password_hash, status, decided_at, created_at)
           VALUES (?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        username,
        key,
        password_hash,
        st,
        decided,
        now
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "user.register",
        "app_user",
        id,
        None,
        Some(&json!({ "username": username, "status": st, "method": method })),
    )
    .await?;
    let user = sqlx::query_as!(
        User,
        "SELECT id, username, status, locale, created_at, last_login_at, decided_at, anonymized_at
         FROM app_user WHERE id = ?",
        id
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    Ok(user)
}

/// Login correcto: marca la hora y lo audita (`method`: `password` o el id del plugin).
pub async fn record_login(tx: &mut Tx<'_>, user_id: i64, method: &str) -> DbResult<()> {
    let now = tx.now;
    sqlx::query!(
        "UPDATE app_user SET last_login_at = ? WHERE id = ?",
        now,
        user_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "user.login",
        "app_user",
        user_id,
        None,
        Some(&json!({ "method": method })),
    )
    .await?;
    claim_identity_characters(tx, user_id).await?;
    Ok(())
}

/// Aprueba o rechaza un registro pendiente. Rechazar cierra sus sesiones.
pub async fn decide(tx: &mut Tx<'_>, user_id: i64, approve: bool) -> DbResult<()> {
    let status = sqlx::query_scalar!(
        "SELECT status FROM app_user WHERE id = ? AND anonymized_at IS NULL",
        user_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    if status != AccountStatus::Pending.as_str() {
        return Err(DomainError::InvalidValue {
            field: "status",
            value: status,
        }
        .into());
    }
    let now = tx.now;
    let new = if approve {
        AccountStatus::Active
    } else {
        AccountStatus::Rejected
    }
    .as_str();
    sqlx::query!(
        "UPDATE app_user SET status = ?, decided_at = ? WHERE id = ?",
        new,
        now,
        user_id
    )
    .execute(&mut *tx.tx)
    .await?;
    if approve {
        claim_identity_characters(tx, user_id).await?;
    } else {
        sqlx::query!("DELETE FROM user_session WHERE user_id = ?", user_id)
            .execute(&mut *tx.tx)
            .await?;
    }
    audit::record(
        tx,
        if approve {
            "user.approve"
        } else {
            "user.reject"
        },
        "app_user",
        user_id,
        Some(&json!({ "status": status })),
        Some(&json!({ "status": new })),
    )
    .await?;
    Ok(())
}

/// Correo del usuario (opcional; sirve para recuperar la contraseña, D-98).
pub async fn email(pool: &sqlx::SqlitePool, user_id: i64) -> DbResult<Option<String>> {
    Ok(
        sqlx::query_scalar!("SELECT email FROM app_user WHERE id = ?", user_id)
            .fetch_optional(pool)
            .await?
            .flatten(),
    )
}

/// Pone o quita el correo. Dos cuentas no pueden tener el mismo (sin distinguir mayúsculas).
/// En la auditoría no se guarda el correo (es un dato personal), solo que cambió.
pub async fn set_email(tx: &mut Tx<'_>, user_id: i64, email: Option<&str>) -> DbResult<()> {
    let email = match email.map(str::trim).filter(|e| !e.is_empty()) {
        Some(e) => Some(normalize_email(e)?),
        None => None,
    };
    if let Some(e) = &email {
        let taken = sqlx::query_scalar!(
            "SELECT COUNT(*) FROM app_user WHERE lower(email) = lower(?) AND id <> ?",
            e,
            user_id
        )
        .fetch_one(&mut *tx.tx)
        .await?;
        if taken > 0 {
            return Err(DomainError::EmailTaken.into());
        }
    }
    let before = sqlx::query_scalar!("SELECT email FROM app_user WHERE id = ?", user_id)
        .fetch_one(&mut *tx.tx)
        .await?;
    if before == email {
        return Ok(());
    }
    sqlx::query!("UPDATE app_user SET email = ? WHERE id = ?", email, user_id)
        .execute(&mut *tx.tx)
        .await?;
    audit::record(
        tx,
        "user.email",
        "app_user",
        user_id,
        Some(&json!({ "email": before.is_some() })),
        Some(&json!({ "email": email.is_some() })),
    )
    .await?;
    Ok(())
}

/// Cuenta activa por nombre de usuario o por correo, con su correo (para "he olvidado la
/// contraseña").
pub async fn by_login_or_email(
    pool: &sqlx::SqlitePool,
    text: &str,
) -> DbResult<Option<(i64, Option<String>, Option<String>)>> {
    let t = text.trim();
    let key = username_key(t);
    let row = sqlx::query!(
        "SELECT id, email, locale FROM app_user
         WHERE anonymized_at IS NULL AND status = 'active'
           AND (username_key = ? OR lower(email) = lower(?))
         LIMIT 1",
        key,
        t
    )
    .fetch_optional(pool)
    .await?;
    Ok(row.map(|r| (r.id, r.email, r.locale)))
}

/// Cambia la contraseña (ya cifrada) y cierra las demás sesiones del usuario.
pub async fn set_password(
    tx: &mut Tx<'_>,
    user_id: i64,
    password_hash: &str,
    keep_session_hash: Option<&str>,
) -> DbResult<()> {
    sqlx::query!(
        "UPDATE app_user SET password_hash = ? WHERE id = ?",
        password_hash,
        user_id
    )
    .execute(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "DELETE FROM user_session WHERE user_id = ? AND token_hash IS NOT ?",
        user_id,
        keep_session_hash
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(tx, "user.password", "app_user", user_id, None, None).await?;
    Ok(())
}

pub async fn identities(pool: &sqlx::SqlitePool, user_id: i64) -> DbResult<Vec<Identity>> {
    Ok(sqlx::query_as!(
        Identity,
        "SELECT provider, account_id, display_name, created_at, last_login_at
         FROM user_identity WHERE user_id = ? ORDER BY provider",
        user_id
    )
    .fetch_all(pool)
    .await?)
}

/// Usuario vinculado a una cuenta externa.
pub async fn by_identity(
    pool: &sqlx::SqlitePool,
    provider: &str,
    account_id: &str,
) -> DbResult<Option<i64>> {
    Ok(sqlx::query_scalar!(
        "SELECT user_id FROM user_identity WHERE provider = ? AND account_id = ?",
        provider,
        account_id
    )
    .fetch_optional(pool)
    .await?)
}

/// Vincula una cuenta externa. Falla si ya está vinculada a otro usuario o si el usuario ya
/// tiene otra cuenta de ese proveedor.
pub async fn link_identity(
    tx: &mut Tx<'_>,
    user_id: i64,
    provider: &str,
    account_id: &str,
    display_name: Option<&str>,
) -> DbResult<()> {
    let existing = sqlx::query!(
        "SELECT user_id, account_id FROM user_identity
         WHERE (provider = ? AND account_id = ?) OR (provider = ? AND user_id = ?)",
        provider,
        account_id,
        provider,
        user_id
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    if let Some(e) = existing.first() {
        if e.user_id == user_id && e.account_id == account_id && existing.len() == 1 {
            return Ok(());
        }
        return Err(DomainError::IdentityTaken.into());
    }
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO user_identity (user_id, provider, account_id, display_name, created_at) VALUES (?, ?, ?, ?, ?)",
        user_id,
        provider,
        account_id,
        display_name,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "user.identity.link",
        "app_user",
        user_id,
        None,
        Some(&json!({ "provider": provider, "display_name": display_name })),
    )
    .await?;
    claim_identity_characters(tx, user_id).await?;
    Ok(())
}

/// Login con una cuenta externa ya vinculada: actualiza su nombre visible y la hora.
pub async fn touch_identity(
    tx: &mut Tx<'_>,
    provider: &str,
    account_id: &str,
    display_name: Option<&str>,
) -> DbResult<()> {
    let now = tx.now;
    sqlx::query!(
        "UPDATE user_identity SET display_name = COALESCE(?, display_name), last_login_at = ?
         WHERE provider = ? AND account_id = ?",
        display_name,
        now,
        provider,
        account_id
    )
    .execute(&mut *tx.tx)
    .await?;
    Ok(())
}

/// Desvincula una cuenta externa. No se permite quitar la última forma de entrar.
pub async fn unlink_identity(tx: &mut Tx<'_>, user_id: i64, provider: &str) -> DbResult<()> {
    let has_password = sqlx::query_scalar!(
        "SELECT password_hash IS NOT NULL FROM app_user WHERE id = ?",
        user_id
    )
    .fetch_one(&mut *tx.tx)
    .await?
        != 0;
    let others = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM user_identity WHERE user_id = ? AND provider <> ?",
        user_id,
        provider
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    if !has_password && others == 0 {
        return Err(DomainError::LastLoginMethod.into());
    }
    let n = sqlx::query!(
        "DELETE FROM user_identity WHERE user_id = ? AND provider = ?",
        user_id,
        provider
    )
    .execute(&mut *tx.tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(DomainError::NotFound.into());
    }
    audit::record(
        tx,
        "user.identity.unlink",
        "app_user",
        user_id,
        Some(&json!({ "provider": provider })),
        None,
    )
    .await?;
    Ok(())
}

pub async fn set_locale(tx: &mut Tx<'_>, user_id: i64, locale: Option<&str>) -> DbResult<()> {
    if let Some(l) = locale
        && !LOCALES.contains(&l)
    {
        return Err(DomainError::InvalidValue {
            field: "locale",
            value: l.to_owned(),
        }
        .into());
    }
    let before = sqlx::query_scalar!("SELECT locale FROM app_user WHERE id = ?", user_id)
        .fetch_one(&mut *tx.tx)
        .await?;
    sqlx::query!(
        "UPDATE app_user SET locale = ? WHERE id = ?",
        locale,
        user_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "user.locale",
        "app_user",
        user_id,
        Some(&json!({ "locale": before })),
        Some(&json!({ "locale": locale })),
    )
    .await?;
    Ok(())
}

/// Todo lo que el sistema guarda de un usuario (RGPD: exportar).
pub async fn export(pool: &sqlx::SqlitePool, user_id: i64) -> DbResult<serde_json::Value> {
    let user = get(pool, user_id).await?.ok_or(DomainError::NotFound)?;
    let email = email(pool, user_id).await?;
    let identities = identities(pool, user_id).await?;
    let characters = sqlx::query!(
        "SELECT id, region, name, surname, claim_status, claim_method, claimed_at FROM game_character WHERE user_id = ?",
        user_id
    )
    .fetch_all(pool)
    .await?;
    let characters: Vec<_> = characters
        .into_iter()
        .map(|c| json!({"id": c.id, "region": c.region, "name": c.name, "surname": c.surname,
                        "claim_status": c.claim_status, "claim_method": c.claim_method, "claimed_at": c.claimed_at}))
        .collect();
    let signups = sqlx::query!(
        "SELECT s.event_id, s.character_id, s.kind, s.status, s.role, s.comment, s.created_at, s.updated_at
         FROM signup s JOIN game_character c ON c.id = s.character_id WHERE c.user_id = ?",
        user_id
    )
    .fetch_all(pool)
    .await?;
    let signups: Vec<_> = signups
        .into_iter()
        .map(|s| json!({"event_id": s.event_id, "character_id": s.character_id, "kind": s.kind, "status": s.status,
                        "role": s.role, "comment": s.comment, "created_at": s.created_at, "updated_at": s.updated_at}))
        .collect();
    let notifications = sqlx::query!(
        "SELECT kind, params_json, link, created_at, read_at FROM notification WHERE user_id = ? ORDER BY id",
        user_id
    )
    .fetch_all(pool)
    .await?;
    let notifications: Vec<_> = notifications
        .into_iter()
        .map(|n| json!({"kind": n.kind, "params": n.params_json, "link": n.link, "created_at": n.created_at, "read_at": n.read_at}))
        .collect();
    let audit = sqlx::query!(
        "SELECT at, action, entity_kind, entity_id FROM audit_log WHERE actor_user_id = ? ORDER BY id",
        user_id
    )
    .fetch_all(pool)
    .await?;
    let audit: Vec<_> = audit
        .into_iter()
        .map(|a| json!({"at": a.at, "action": a.action, "entity_kind": a.entity_kind, "entity_id": a.entity_id}))
        .collect();
    Ok(json!({
        "user": user,
        "email": email,
        "linked_accounts": identities,
        "characters": characters,
        "signups": signups,
        "notifications": notifications,
        "actions": audit,
    }))
}

/// Anonimiza un usuario (RGPD: borrar). La fila se conserva para que la auditoría siga siendo
/// coherente; sus pjs vuelven a estar sin reclamar y se retiran sus sign-ups futuros.
pub async fn anonymize(tx: &mut Tx<'_>, user_id: i64) -> DbResult<()> {
    let now = tx.now;
    let before = sqlx::query!(
        "SELECT username, (SELECT COUNT(*) FROM user_identity WHERE user_id = app_user.id) AS \"identities!: i64\"
         FROM app_user WHERE id = ?",
        user_id
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "UPDATE signup SET withdrawn_at = ?
         WHERE withdrawn_at IS NULL
           AND character_id IN (SELECT id FROM game_character WHERE user_id = ?)
           AND event_id IN (SELECT id FROM raid_event WHERE starts_at > ?)",
        now,
        user_id,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "UPDATE game_character SET user_id = NULL, claim_status = 'unclaimed', claim_method = NULL,
                claimed_at = NULL, updated_at = ?
         WHERE user_id = ?",
        now,
        user_id
    )
    .execute(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "UPDATE app_user SET bnet_account_id = NULL, battletag = NULL, discord_user_id = NULL, locale = NULL,
                username = NULL, username_key = NULL, password_hash = NULL, email = NULL, anonymized_at = ?
         WHERE id = ?",
        now,
        user_id
    )
    .execute(&mut *tx.tx)
    .await?;
    sqlx::query!("DELETE FROM user_identity WHERE user_id = ?", user_id)
        .execute(&mut *tx.tx)
        .await?;
    sqlx::query!("DELETE FROM password_reset WHERE user_id = ?", user_id)
        .execute(&mut *tx.tx)
        .await?;
    sqlx::query!(
        "DELETE FROM user_session WHERE user_id = ? OR view_as_user_id = ?",
        user_id,
        user_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "user.anonymize",
        "app_user",
        user_id,
        Some(&json!({ "had_username": before.username.is_some(), "linked_accounts": before.identities })),
        Some(&json!({ "anonymized_at": now })),
    )
    .await?;
    Ok(())
}

/// Personajes de la guild que una cuenta externa dice tener (D-104). Sustituye la lista
/// anterior de esa cuenta.
pub async fn set_identity_characters(
    tx: &mut Tx<'_>,
    provider: &str,
    account_id: &str,
    character_ids: &[i64],
) -> DbResult<()> {
    sqlx::query!(
        "DELETE FROM identity_character WHERE provider = ? AND account_id = ?",
        provider,
        account_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let now = tx.now;
    for id in character_ids {
        sqlx::query!(
            "INSERT OR IGNORE INTO identity_character (provider, account_id, character_id, seen_at)
             VALUES (?, ?, ?, ?)",
            provider,
            account_id,
            id,
            now
        )
        .execute(&mut *tx.tx)
        .await?;
    }
    Ok(())
}

/// Reclama para el usuario (si está activo) los pjs sin dueño que tienen sus cuentas externas
/// vinculadas (`método = bnet`, D-72). Devuelve cuántos reclamó.
pub async fn claim_identity_characters(tx: &mut Tx<'_>, user_id: i64) -> DbResult<u32> {
    let active = sqlx::query_scalar!(
        "SELECT status FROM app_user WHERE id = ? AND anonymized_at IS NULL",
        user_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .is_some_and(|s| s == AccountStatus::Active.as_str());
    if !active {
        return Ok(0);
    }
    let ids = sqlx::query_scalar!(
        "SELECT ic.character_id FROM identity_character ic
         JOIN user_identity ui ON ui.provider = ic.provider AND ui.account_id = ic.account_id
         JOIN game_character c ON c.id = ic.character_id
         WHERE ui.user_id = ? AND c.in_guild = 1
           AND (c.claim_status = 'unclaimed' OR (c.claim_status = 'pending' AND c.user_id = ?))
         ORDER BY ic.character_id",
        user_id,
        user_id
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    let mut n = 0;
    for id in ids {
        if crate::characters::claim_bnet(tx, user_id, id).await? {
            n += 1;
        }
    }
    Ok(n)
}
