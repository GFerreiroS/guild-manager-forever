//! Plugins: instalación, concesiones, configuración, secretos (cifrados fuera de aquí),
//! datos, almacén privado, tareas programadas, propuestas y logs.

use raidmgr_domain::{DomainError, GrantMode};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{DbResult, Tx, audit};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct PluginRow {
    pub id: String,
    pub version: String,
    pub api_version: String,
    pub wasm_sha256: String,
    pub manifest_json: String,
    pub source: String,
    pub enabled: bool,
    pub installed_at: i64,
    pub updated_at: i64,
    pub consecutive_failures: i64,
    pub disabled_reason: Option<String>,
}

pub async fn list(pool: &sqlx::SqlitePool) -> DbResult<Vec<PluginRow>> {
    Ok(sqlx::query_as!(
        PluginRow,
        r#"SELECT id AS "id!", version, api_version, wasm_sha256, manifest_json, source, enabled AS "enabled: bool",
                  installed_at, updated_at, consecutive_failures, disabled_reason
           FROM plugin WHERE uninstalled_at IS NULL ORDER BY id"#
    )
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &sqlx::SqlitePool, id: &str) -> DbResult<Option<PluginRow>> {
    Ok(sqlx::query_as!(
        PluginRow,
        r#"SELECT id AS "id!", version, api_version, wasm_sha256, manifest_json, source, enabled AS "enabled: bool",
                  installed_at, updated_at, consecutive_failures, disabled_reason
           FROM plugin WHERE id = ? AND uninstalled_at IS NULL"#,
        id
    )
    .fetch_optional(pool)
    .await?)
}

/// Resultado de registrar un plugin encontrado en disco.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registered {
    New,
    Updated,
    Unchanged,
}

/// Registra o actualiza un plugin copiado a mano en `plugins/`.
///
/// Un plugin nuevo queda **desactivado**, con lecturas concedidas y escrituras en modo
/// **nada** (D-86); el GM revisa y las activa. En una actualización, las capacidades nuevas quedan
/// sin conceder (equivale a `deny`) hasta que el GM las apruebe.
pub async fn register(
    tx: &mut Tx<'_>,
    id: &str,
    version: &str,
    api_version: &str,
    sha256: &str,
    manifest: &Value,
    read_caps: &[String],
    write_caps: &[String],
) -> DbResult<Registered> {
    let now = tx.now;
    let manifest_s = manifest.to_string();
    let existing = sqlx::query!(
        "SELECT version, wasm_sha256, uninstalled_at FROM plugin WHERE id = ?",
        id
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    match existing {
        Some(e) if e.uninstalled_at.is_none() => {
            if e.wasm_sha256 == sha256 && e.version == version {
                return Ok(Registered::Unchanged);
            }
            sqlx::query!(
                "UPDATE plugin SET version = ?, api_version = ?, wasm_sha256 = ?, manifest_json = ?, updated_at = ? WHERE id = ?",
                version,
                api_version,
                sha256,
                manifest_s,
                now,
                id
            )
            .execute(&mut *tx.tx)
            .await?;
            // Permisos que la versión nueva pide y la anterior no: empiezan denegados hasta
            // que el GM los apruebe (contrato, regla 10).
            let caps = read_caps
                .iter()
                .map(|c| format!("read:{c}"))
                .chain(write_caps.iter().map(|c| format!("write:{c}")));
            let deny = GrantMode::Deny.as_str();
            for cap in caps {
                sqlx::query!(
                    "INSERT OR IGNORE INTO plugin_grant (plugin_id, capability, roster_id, mode, granted_by, granted_at)
                     VALUES (?, ?, NULL, ?, NULL, ?)",
                    id,
                    cap,
                    deny,
                    now
                )
                .execute(&mut *tx.tx)
                .await?;
            }
            audit::record(
                tx,
                "plugin.update",
                "plugin",
                id,
                Some(&json!({ "version": e.version, "sha256": e.wasm_sha256 })),
                Some(&json!({ "version": version, "sha256": sha256 })),
            )
            .await?;
            Ok(Registered::Updated)
        }
        existing => {
            let reinstall = existing.is_some();
            if reinstall {
                // Desinstalado antes (D-102): vuelve como nuevo, desactivado y sin escrituras.
                sqlx::query!(
                    "UPDATE plugin SET version = ?, api_version = ?, wasm_sha256 = ?, manifest_json = ?,
                         source = 'manual', enabled = 0, installed_by = NULL, installed_at = ?,
                         updated_at = ?, consecutive_failures = 0, disabled_reason = NULL,
                         uninstalled_at = NULL
                     WHERE id = ?",
                    version,
                    api_version,
                    sha256,
                    manifest_s,
                    now,
                    now,
                    id
                )
                .execute(&mut *tx.tx)
                .await?;
                sqlx::query!("DELETE FROM plugin_grant WHERE plugin_id = ?", id)
                    .execute(&mut *tx.tx)
                    .await?;
            } else {
                sqlx::query!(
                    "INSERT INTO plugin (id, version, api_version, wasm_sha256, manifest_json, installed_at, updated_at)
                     VALUES (?, ?, ?, ?, ?, ?, ?)",
                    id,
                    version,
                    api_version,
                    sha256,
                    manifest_s,
                    now,
                    now
                )
                .execute(&mut *tx.tx)
                .await?;
            }
            for cap in read_caps {
                insert_grant(tx, id, &format!("read:{cap}"), None, GrantMode::Direct).await?;
            }
            for cap in write_caps {
                // Las escrituras empiezan en "nada": el GM las activa a mano (D-86). Salvo
                // `identity` (D-104): solo confirma logins, y el login no aparece hasta que el GM
                // activa el plugin y pone sus secretos.
                let mode = if cap == "identity" {
                    GrantMode::Direct
                } else {
                    GrantMode::Deny
                };
                insert_grant(tx, id, &format!("write:{cap}"), None, mode).await?;
            }
            audit::record(
                tx,
                "plugin.install",
                "plugin",
                id,
                None,
                Some(&json!({ "version": version, "sha256": sha256 })),
            )
            .await?;
            Ok(Registered::New)
        }
    }
}

async fn insert_grant(
    tx: &mut Tx<'_>,
    plugin_id: &str,
    capability: &str,
    roster_id: Option<i64>,
    mode: GrantMode,
) -> DbResult<()> {
    let m = mode.as_str();
    let now = tx.now;
    let by = tx.actor.user_id();
    sqlx::query!(
        "INSERT INTO plugin_grant (plugin_id, capability, roster_id, mode, granted_by, granted_at) VALUES (?, ?, ?, ?, ?, ?)",
        plugin_id,
        capability,
        roster_id,
        m,
        by,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    Ok(())
}

/// Desinstala un plugin (D-102): queda marcado (la auditoría lo referencia), desactivado y sin
/// concesiones, tareas ni entregas pendientes. Con `purge`, además se borran sus datos, su
/// almacén, configuración, secretos, logs y los permisos de personas sobre él.
pub async fn uninstall(tx: &mut Tx<'_>, id: &str, purge: bool) -> DbResult<()> {
    let row = sqlx::query!(
        "SELECT version FROM plugin WHERE id = ? AND uninstalled_at IS NULL",
        id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    let now = tx.now;
    sqlx::query!(
        "UPDATE plugin SET enabled = 0, uninstalled_at = ?, updated_at = ? WHERE id = ?",
        now,
        now,
        id
    )
    .execute(&mut *tx.tx)
    .await?;
    sqlx::query!("DELETE FROM plugin_grant WHERE plugin_id = ?", id)
        .execute(&mut *tx.tx)
        .await?;
    sqlx::query!("DELETE FROM plugin_schedule_run WHERE plugin_id = ?", id)
        .execute(&mut *tx.tx)
        .await?;
    sqlx::query!(
        "DELETE FROM event_delivery WHERE plugin_id = ? AND delivered_at IS NULL",
        id
    )
    .execute(&mut *tx.tx)
    .await?;
    if purge {
        sqlx::query!("DELETE FROM plugin_data WHERE plugin_id = ?", id)
            .execute(&mut *tx.tx)
            .await?;
        sqlx::query!("DELETE FROM plugin_kv WHERE plugin_id = ?", id)
            .execute(&mut *tx.tx)
            .await?;
        sqlx::query!("DELETE FROM plugin_config WHERE plugin_id = ?", id)
            .execute(&mut *tx.tx)
            .await?;
        sqlx::query!("DELETE FROM plugin_secret WHERE plugin_id = ?", id)
            .execute(&mut *tx.tx)
            .await?;
        sqlx::query!("DELETE FROM plugin_log WHERE plugin_id = ?", id)
            .execute(&mut *tx.tx)
            .await?;
        let area = format!("plugin:{id}");
        sqlx::query!("DELETE FROM permission_override WHERE area = ?", area)
            .execute(&mut *tx.tx)
            .await?;
    }
    audit::record(
        tx,
        "plugin.uninstall",
        "plugin",
        id,
        Some(&json!({ "version": row.version })),
        Some(&json!({ "purge": purge })),
    )
    .await
}

/// Marca un plugin como instalado desde un marketplace por quien hace la transacción.
pub async fn mark_marketplace(tx: &mut Tx<'_>, id: &str) -> DbResult<()> {
    let by = tx.actor.user_id();
    sqlx::query!(
        "UPDATE plugin SET source = 'marketplace', installed_by = COALESCE(installed_by, ?) WHERE id = ?",
        by,
        id
    )
    .execute(&mut *tx.tx)
    .await?;
    Ok(())
}

pub async fn set_enabled(tx: &mut Tx<'_>, id: &str, enabled: bool) -> DbResult<()> {
    let before = sqlx::query_scalar!(
        r#"SELECT enabled AS "e: bool" FROM plugin WHERE id = ?"#,
        id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    let now = tx.now;
    sqlx::query!(
        "UPDATE plugin SET enabled = ?, consecutive_failures = CASE WHEN ? THEN 0 ELSE consecutive_failures END,
                disabled_reason = CASE WHEN ? THEN NULL ELSE disabled_reason END, updated_at = ? WHERE id = ?",
        enabled,
        enabled,
        enabled,
        now,
        id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        if enabled {
            "plugin.enable"
        } else {
            "plugin.disable"
        },
        "plugin",
        id,
        Some(&json!({ "enabled": before })),
        Some(&json!({ "enabled": enabled })),
    )
    .await?;
    Ok(())
}

/// Fallo de una llamada. Devuelve `true` si el plugin se ha desactivado por superar el límite.
pub async fn record_failure(
    tx: &mut Tx<'_>,
    id: &str,
    max_failures: i64,
    error: &str,
) -> DbResult<bool> {
    let failures = sqlx::query_scalar!(
        "UPDATE plugin SET consecutive_failures = consecutive_failures + 1 WHERE id = ? RETURNING consecutive_failures",
        id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .unwrap_or(0);
    if failures >= max_failures {
        let now = tx.now;
        let reason = format!("{failures} fallos seguidos: {error}");
        sqlx::query!("UPDATE plugin SET enabled = 0, disabled_reason = ?, updated_at = ? WHERE id = ? AND enabled = 1", reason, now, id)
            .execute(&mut *tx.tx)
            .await?;
        audit::record(
            tx,
            "plugin.auto_disable",
            "plugin",
            id,
            Some(&json!({ "enabled": true })),
            Some(&json!({ "enabled": false, "reason": reason })),
        )
        .await?;
        crate::notifications::notify_gms(
            tx,
            "notif-plugin-disabled",
            &json!({ "plugin": id }),
            Some("/admin/plugins"),
        )
        .await?;
        return Ok(true);
    }
    Ok(false)
}

pub async fn record_success(pool: &sqlx::SqlitePool, id: &str) -> DbResult<()> {
    sqlx::query!(
        "UPDATE plugin SET consecutive_failures = 0 WHERE id = ? AND consecutive_failures <> 0",
        id
    )
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Concesiones
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Grant {
    pub capability: String,
    pub roster_id: Option<i64>,
    pub mode: String,
}

pub async fn grants(pool: &sqlx::SqlitePool, plugin_id: &str) -> DbResult<Vec<Grant>> {
    Ok(sqlx::query_as!(
        Grant,
        "SELECT capability, roster_id, mode FROM plugin_grant WHERE plugin_id = ? ORDER BY capability, roster_id",
        plugin_id
    )
    .fetch_all(pool)
    .await?)
}

/// Modo efectivo: el override del roster si existe; si no, el global; si no hay, `None` (= denegado).
pub async fn effective_mode(
    pool: &sqlx::SqlitePool,
    plugin_id: &str,
    capability: &str,
    roster_id: Option<i64>,
) -> DbResult<Option<GrantMode>> {
    let mode = sqlx::query_scalar!(
        "SELECT mode FROM plugin_grant WHERE plugin_id = ? AND capability = ? AND (roster_id IS NULL OR roster_id = ?)
         ORDER BY roster_id IS NULL LIMIT 1",
        plugin_id,
        capability,
        roster_id
    )
    .fetch_optional(pool)
    .await?;
    Ok(mode.and_then(|m| m.parse().ok()))
}

/// El GM concede (o cambia) una capacidad.
pub async fn set_grant(
    tx: &mut Tx<'_>,
    plugin_id: &str,
    capability: &str,
    roster_id: Option<i64>,
    mode: GrantMode,
) -> DbResult<()> {
    let before = sqlx::query_scalar!(
        "SELECT mode FROM plugin_grant WHERE plugin_id = ? AND capability = ? AND COALESCE(roster_id, 0) = COALESCE(?, 0)",
        plugin_id,
        capability,
        roster_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    let m = mode.as_str();
    let now = tx.now;
    let by = tx.actor.user_id();
    if before.is_some() {
        sqlx::query!(
            "UPDATE plugin_grant SET mode = ?, granted_by = ?, granted_at = ?
             WHERE plugin_id = ? AND capability = ? AND COALESCE(roster_id, 0) = COALESCE(?, 0)",
            m,
            by,
            now,
            plugin_id,
            capability,
            roster_id
        )
        .execute(&mut *tx.tx)
        .await?;
    } else {
        insert_grant(tx, plugin_id, capability, roster_id, mode).await?;
    }
    audit::record(
        tx,
        "plugin.grant",
        "plugin",
        plugin_id,
        Some(&json!({ "capability": capability, "roster_id": roster_id, "mode": before })),
        Some(&json!({ "capability": capability, "roster_id": roster_id, "mode": m })),
    )
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Configuración
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ConfigRow {
    pub roster_id: Option<i64>,
    pub enabled: bool,
    pub config_json: String,
}

pub async fn configs(pool: &sqlx::SqlitePool, plugin_id: &str) -> DbResult<Vec<ConfigRow>> {
    Ok(sqlx::query_as!(
        ConfigRow,
        r#"SELECT roster_id, enabled AS "enabled: bool", config_json FROM plugin_config WHERE plugin_id = ? ORDER BY roster_id"#,
        plugin_id
    )
    .fetch_all(pool)
    .await?)
}

pub async fn set_config(
    tx: &mut Tx<'_>,
    plugin_id: &str,
    roster_id: Option<i64>,
    enabled: bool,
    config: &Value,
) -> DbResult<()> {
    let before = sqlx::query!(
        r#"SELECT enabled AS "enabled: bool", config_json FROM plugin_config WHERE plugin_id = ? AND COALESCE(roster_id, 0) = COALESCE(?, 0)"#,
        plugin_id,
        roster_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    let c = config.to_string();
    let now = tx.now;
    let by = tx.actor.user_id();
    if before.is_some() {
        sqlx::query!(
            "UPDATE plugin_config SET enabled = ?, config_json = ?, updated_by = ?, updated_at = ?
             WHERE plugin_id = ? AND COALESCE(roster_id, 0) = COALESCE(?, 0)",
            enabled,
            c,
            by,
            now,
            plugin_id,
            roster_id
        )
        .execute(&mut *tx.tx)
        .await?;
    } else {
        sqlx::query!(
            "INSERT INTO plugin_config (plugin_id, roster_id, enabled, config_json, updated_by, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
            plugin_id,
            roster_id,
            enabled,
            c,
            by,
            now
        )
        .execute(&mut *tx.tx)
        .await?;
    }
    audit::record(tx, "plugin.config", "plugin", plugin_id,
        before.map(|b| json!({ "roster_id": roster_id, "enabled": b.enabled, "config": b.config_json })).as_ref(),
        Some(&json!({ "roster_id": roster_id, "enabled": enabled, "config": c })))
        .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Secretos (el cifrado lo hace quien llama; aquí solo nonce + texto cifrado)
// ---------------------------------------------------------------------------

pub async fn set_secret(
    tx: &mut Tx<'_>,
    plugin_id: &str,
    name: &str,
    nonce: &[u8],
    ciphertext: &[u8],
) -> DbResult<()> {
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO plugin_secret (plugin_id, name, nonce, ciphertext, updated_at) VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (plugin_id, name) DO UPDATE SET nonce = excluded.nonce, ciphertext = excluded.ciphertext, updated_at = excluded.updated_at",
        plugin_id,
        name,
        nonce,
        ciphertext,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    // El valor nunca va a la auditoría.
    audit::record(
        tx,
        "plugin.secret.set",
        "plugin",
        plugin_id,
        None,
        Some(&json!({ "name": name })),
    )
    .await?;
    Ok(())
}

pub async fn secret(
    pool: &sqlx::SqlitePool,
    plugin_id: &str,
    name: &str,
) -> DbResult<Option<(Vec<u8>, Vec<u8>)>> {
    let r = sqlx::query!(
        "SELECT nonce, ciphertext FROM plugin_secret WHERE plugin_id = ? AND name = ?",
        plugin_id,
        name
    )
    .fetch_optional(pool)
    .await?;
    Ok(r.map(|r| (r.nonce, r.ciphertext)))
}

pub async fn secret_names(pool: &sqlx::SqlitePool, plugin_id: &str) -> DbResult<Vec<String>> {
    Ok(sqlx::query_scalar!(
        "SELECT name FROM plugin_secret WHERE plugin_id = ? ORDER BY name",
        plugin_id
    )
    .fetch_all(pool)
    .await?)
}

// ---------------------------------------------------------------------------
// Datos (legibles por todos los plugins salvo los privados) y kv (privado)
// ---------------------------------------------------------------------------

/// Lee un dato. `reader` es el plugin que lee: si no es el dueño, no ve los privados.
pub async fn data_get(
    pool: &sqlx::SqlitePool,
    owner: &str,
    reader: &str,
    kind: &str,
    entity_id: i64,
    key: &str,
) -> DbResult<Option<String>> {
    Ok(sqlx::query_scalar!(
        "SELECT data_json FROM plugin_data WHERE plugin_id = ?1 AND entity_kind = ?2 AND entity_id = ?3 AND key = ?4
           AND (is_private = 0 OR plugin_id = ?5)",
        owner,
        kind,
        entity_id,
        key,
        reader
    )
    .fetch_optional(pool)
    .await?)
}

pub async fn data_keys(
    pool: &sqlx::SqlitePool,
    owner: &str,
    reader: &str,
    kind: &str,
    entity_id: i64,
) -> DbResult<Vec<String>> {
    Ok(sqlx::query_scalar!(
        "SELECT key FROM plugin_data WHERE plugin_id = ?1 AND entity_kind = ?2 AND entity_id = ?3 AND (is_private = 0 OR plugin_id = ?4)
         ORDER BY key",
        owner,
        kind,
        entity_id,
        reader
    )
    .fetch_all(pool)
    .await?)
}

/// Datos públicos de todos los plugins para una entidad (para pintar en la web).
pub async fn data_for_entity(
    pool: &sqlx::SqlitePool,
    kind: &str,
    entity_id: i64,
) -> DbResult<Vec<(String, String, String)>> {
    let rows = sqlx::query!(
        "SELECT plugin_id, key, data_json FROM plugin_data WHERE entity_kind = ? AND entity_id = ? AND is_private = 0 ORDER BY plugin_id, key",
        kind,
        entity_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.plugin_id, r.key, r.data_json))
        .collect())
}

pub async fn data_put(
    pool: &sqlx::SqlitePool,
    owner: &str,
    kind: &str,
    entity_id: i64,
    key: &str,
    data: &str,
    private: bool,
    now: i64,
) -> DbResult<()> {
    sqlx::query!(
        "INSERT INTO plugin_data (plugin_id, entity_kind, entity_id, key, data_json, is_private, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (plugin_id, entity_kind, entity_id, key) DO UPDATE SET data_json = excluded.data_json,
           is_private = excluded.is_private, updated_at = excluded.updated_at",
        owner,
        kind,
        entity_id,
        key,
        data,
        private,
        now
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn data_delete(
    pool: &sqlx::SqlitePool,
    owner: &str,
    kind: &str,
    entity_id: i64,
    key: &str,
) -> DbResult<()> {
    sqlx::query!("DELETE FROM plugin_data WHERE plugin_id = ? AND entity_kind = ? AND entity_id = ? AND key = ?", owner, kind, entity_id, key)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn kv_get(
    pool: &sqlx::SqlitePool,
    plugin_id: &str,
    key: &str,
) -> DbResult<Option<Vec<u8>>> {
    Ok(sqlx::query_scalar!(
        "SELECT value FROM plugin_kv WHERE plugin_id = ? AND key = ?",
        plugin_id,
        key
    )
    .fetch_optional(pool)
    .await?)
}

pub async fn kv_set(
    pool: &sqlx::SqlitePool,
    plugin_id: &str,
    key: &str,
    value: &[u8],
    now: i64,
) -> DbResult<()> {
    sqlx::query!(
        "INSERT INTO plugin_kv (plugin_id, key, value, updated_at) VALUES (?, ?, ?, ?)
         ON CONFLICT (plugin_id, key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
        plugin_id,
        key,
        value,
        now
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn kv_delete(pool: &sqlx::SqlitePool, plugin_id: &str, key: &str) -> DbResult<()> {
    sqlx::query!(
        "DELETE FROM plugin_kv WHERE plugin_id = ? AND key = ?",
        plugin_id,
        key
    )
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Tareas programadas
// ---------------------------------------------------------------------------

pub async fn ensure_job(
    pool: &sqlx::SqlitePool,
    plugin_id: &str,
    job: &str,
    next_run_at: i64,
) -> DbResult<()> {
    sqlx::query!(
        "INSERT INTO plugin_schedule_run (plugin_id, job, next_run_at) VALUES (?, ?, ?) ON CONFLICT DO NOTHING",
        plugin_id,
        job,
        next_run_at
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn due_jobs(pool: &sqlx::SqlitePool, now: i64) -> DbResult<Vec<(String, String)>> {
    let rows = sqlx::query!(
        "SELECT r.plugin_id, r.job FROM plugin_schedule_run r JOIN plugin p ON p.id = r.plugin_id
         WHERE p.enabled = 1 AND r.next_run_at <= ? ORDER BY r.next_run_at",
        now
    )
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|r| (r.plugin_id, r.job)).collect())
}

/// Apunta el resultado de una tarea: `error` es `None` si fue bien (y borra el anterior).
pub async fn job_ran(
    pool: &sqlx::SqlitePool,
    plugin_id: &str,
    job: &str,
    status: &str,
    error: Option<&str>,
    now: i64,
    next_run_at: i64,
) -> DbResult<()> {
    let error: Option<String> = error.map(|e| e.chars().take(500).collect());
    sqlx::query!(
        "UPDATE plugin_schedule_run SET last_run_at = ?, last_status = ?, last_error = ?, next_run_at = ? WHERE plugin_id = ? AND job = ?",
        now,
        status,
        error,
        next_run_at,
        plugin_id,
        job
    )
    .execute(pool)
    .await?;
    Ok(())
}

/// Estado de una tarea programada de un plugin.
#[derive(Debug, Clone, Serialize)]
pub struct JobRun {
    pub job: String,
    pub last_run_at: Option<i64>,
    pub last_status: Option<String>,
    pub last_error: Option<String>,
    pub next_run_at: i64,
}

pub async fn jobs(pool: &sqlx::SqlitePool, plugin_id: &str) -> DbResult<Vec<JobRun>> {
    Ok(sqlx::query_as!(
        JobRun,
        "SELECT job, last_run_at, last_status, last_error, next_run_at FROM plugin_schedule_run WHERE plugin_id = ? ORDER BY job",
        plugin_id
    )
    .fetch_all(pool)
    .await?)
}

/// Plugins con alguna tarea cuya última ejecución falló.
pub async fn failing_plugins(pool: &sqlx::SqlitePool) -> DbResult<Vec<String>> {
    Ok(sqlx::query_scalar!(
        "SELECT DISTINCT plugin_id FROM plugin_schedule_run WHERE last_status = 'error' ORDER BY plugin_id"
    )
    .fetch_all(pool)
    .await?)
}

// ---------------------------------------------------------------------------
// Logs de plugins
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
pub struct LogLine {
    pub at: i64,
    pub level: String,
    pub message: String,
}

pub async fn log(
    pool: &sqlx::SqlitePool,
    plugin_id: &str,
    level: &str,
    message: &str,
    now: i64,
) -> DbResult<()> {
    let msg: String = message.chars().take(2000).collect();
    sqlx::query!(
        "INSERT INTO plugin_log (plugin_id, at, level, message) VALUES (?, ?, ?, ?)",
        plugin_id,
        now,
        level,
        msg
    )
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn logs(pool: &sqlx::SqlitePool, plugin_id: &str, limit: i64) -> DbResult<Vec<LogLine>> {
    Ok(sqlx::query_as!(
        LogLine,
        "SELECT at, level, message FROM plugin_log WHERE plugin_id = ? ORDER BY id DESC LIMIT ?",
        plugin_id,
        limit
    )
    .fetch_all(pool)
    .await?)
}

pub async fn prune_logs(pool: &sqlx::SqlitePool, before: i64) -> DbResult<u64> {
    Ok(sqlx::query!("DELETE FROM plugin_log WHERE at < ?", before)
        .execute(pool)
        .await?
        .rows_affected())
}
