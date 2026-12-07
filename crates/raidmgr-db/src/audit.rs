//! Auditoría append-only: toda escritura deja una fila en la misma transacción.

use serde::Serialize;
use serde_json::Value;

use crate::{Area, Change, DbResult, Tx};

/// Quién escribe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum ActorKind {
    User { user_id: i64, is_developer: bool },
    Plugin(String),
    System,
}

/// Actor de una escritura, con el `request_id` de la petición si la hay.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Actor {
    pub kind: ActorKind,
    pub request_id: Option<String>,
}

impl Actor {
    pub fn user(user_id: i64, is_developer: bool, request_id: Option<String>) -> Self {
        Self {
            kind: ActorKind::User {
                user_id,
                is_developer,
            },
            request_id,
        }
    }
    pub fn plugin(id: &str) -> Self {
        Self {
            kind: ActorKind::Plugin(id.to_owned()),
            request_id: None,
        }
    }
    pub fn system() -> Self {
        Self {
            kind: ActorKind::System,
            request_id: None,
        }
    }
    pub fn user_id(&self) -> Option<i64> {
        match self.kind {
            ActorKind::User { user_id, .. } => Some(user_id),
            _ => None,
        }
    }
    pub fn plugin_id(&self) -> Option<&str> {
        match &self.kind {
            ActorKind::Plugin(p) => Some(p),
            _ => None,
        }
    }
}

/// Escribe una fila de auditoría.
pub async fn record(
    tx: &mut Tx<'_>,
    action: &str,
    entity_kind: &str,
    entity_id: impl ToString,
    before: Option<&Value>,
    after: Option<&Value>,
) -> DbResult<()> {
    record_full(tx, action, entity_kind, entity_id, before, after, None).await
}

/// Igual que [`record`], con el usuario observado en "ver como".
pub async fn record_full(
    tx: &mut Tx<'_>,
    action: &str,
    entity_kind: &str,
    entity_id: impl ToString,
    before: Option<&Value>,
    after: Option<&Value>,
    view_as_user_id: Option<i64>,
) -> DbResult<()> {
    let (kind, user_id, is_dev, plugin_id) = match &tx.actor.kind {
        ActorKind::User {
            user_id,
            is_developer,
        } => ("user", Some(*user_id), i64::from(*is_developer), None),
        ActorKind::Plugin(p) => ("plugin", None, 0, Some(p.clone())),
        ActorKind::System => ("system", None, 0, None),
    };
    let entity_id = entity_id.to_string();
    tx.pending.touch(Change::Area(Area::Audit));
    if let Some(area) = Area::of_entity(entity_kind) {
        tx.pending.touch(Change::Area(area));
    }
    if entity_kind == "app_user"
        && let Ok(id) = entity_id.parse::<i64>()
    {
        tx.pending.touch(Change::User(id));
    }
    let before = before.map(Value::to_string);
    let after = after.map(Value::to_string);
    let request_id = tx.actor.request_id.clone();
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO audit_log (at, actor_kind, actor_user_id, actor_is_developer, actor_plugin_id,
                                view_as_user_id, action, entity_kind, entity_id, before_json, after_json, request_id)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        now,
        kind,
        user_id,
        is_dev,
        plugin_id,
        view_as_user_id,
        action,
        entity_kind,
        entity_id,
        before,
        after,
        request_id
    )
    .execute(&mut *tx.tx)
    .await?;
    Ok(())
}

/// Fila de auditoría para la vista de administración.
#[derive(Debug, Clone, Serialize)]
pub struct AuditEntry {
    pub id: i64,
    pub at: i64,
    pub actor_kind: String,
    pub actor_user_id: Option<i64>,
    pub actor_name: Option<String>,
    pub actor_is_developer: bool,
    pub actor_plugin_id: Option<String>,
    pub view_as_user_id: Option<i64>,
    pub action: String,
    pub entity_kind: Option<String>,
    pub entity_id: Option<String>,
    pub before_json: Option<String>,
    pub after_json: Option<String>,
    pub request_id: Option<String>,
}

/// Filtros de la vista de auditoría.
#[derive(Debug, Clone, Default)]
pub struct AuditFilter {
    pub entity_kind: Option<String>,
    pub entity_id: Option<String>,
    pub actor_user_id: Option<i64>,
    pub action_prefix: Option<String>,
    pub from: Option<i64>,
    pub to: Option<i64>,
    /// Solo lo relacionado con este roster (vista del RL).
    pub roster_id: Option<i64>,
    pub before_id: Option<i64>,
    pub limit: i64,
}

/// Consulta la auditoría (más reciente primero).
pub async fn search(pool: &sqlx::SqlitePool, f: &AuditFilter) -> DbResult<Vec<AuditEntry>> {
    let roster = f.roster_id.map(|r| r.to_string());
    let prefix = f.action_prefix.as_ref().map(|p| format!("{p}%"));
    let limit = f.limit.clamp(1, 500);
    let rows = sqlx::query!(
        r#"SELECT a.id AS "id!", a.at, a.actor_kind, a.actor_user_id, u.username,
                  a.actor_is_developer, a.actor_plugin_id, a.view_as_user_id, a.action,
                  a.entity_kind, a.entity_id, a.before_json, a.after_json, a.request_id
           FROM audit_log a LEFT JOIN app_user u ON u.id = a.actor_user_id
           WHERE (?1 IS NULL OR a.entity_kind = ?1)
             AND (?2 IS NULL OR a.entity_id = ?2)
             AND (?3 IS NULL OR a.actor_user_id = ?3)
             AND (?4 IS NULL OR a.action LIKE ?4)
             AND (?5 IS NULL OR a.at >= ?5)
             AND (?6 IS NULL OR a.at < ?6)
             AND (?7 IS NULL OR (a.entity_kind = 'roster' AND a.entity_id = ?7)
                  OR CAST(json_extract(COALESCE(a.after_json, a.before_json), '$.roster_id') AS TEXT) = ?7)
             AND (?8 IS NULL OR a.id < ?8)
           ORDER BY a.id DESC
           LIMIT ?9"#,
        f.entity_kind,
        f.entity_id,
        f.actor_user_id,
        prefix,
        f.from,
        f.to,
        roster,
        f.before_id,
        limit
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| AuditEntry {
            id: r.id,
            at: r.at,
            actor_kind: r.actor_kind,
            actor_user_id: r.actor_user_id,
            actor_name: r.username,
            actor_is_developer: r.actor_is_developer != 0,
            actor_plugin_id: r.actor_plugin_id,
            view_as_user_id: r.view_as_user_id,
            action: r.action,
            entity_kind: r.entity_kind,
            entity_id: r.entity_id,
            before_json: r.before_json,
            after_json: r.after_json,
            request_id: r.request_id,
        })
        .collect())
}
