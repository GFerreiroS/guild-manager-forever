//! Permisos configurados por el GM (D-93). Solo se guardan las diferencias con los valores
//! por defecto; la decisión sigue en `raidmgr_domain::permissions`.

use std::collections::HashMap;

use raidmgr_domain::DomainError;
use raidmgr_domain::permissions::{Access, Area};
use serde_json::json;

use crate::{DbResult, Tx, audit};

/// A quién van los permisos guardados.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubjectKey {
    Rank(i64),
    RosterLeader,
    RosterOfficer,
}

impl SubjectKey {
    pub fn key(self) -> String {
        match self {
            Self::Rank(n) => format!("rank-{n}"),
            Self::RosterLeader => "roster-leader".to_owned(),
            Self::RosterOfficer => "roster-officer".to_owned(),
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "roster-leader" => Some(Self::RosterLeader),
            "roster-officer" => Some(Self::RosterOfficer),
            _ => s
                .strip_prefix("rank-")
                .and_then(|n| n.parse::<i64>().ok())
                .filter(|n| (0..=9).contains(n))
                .map(Self::Rank),
        }
    }
}

/// Prefijo del área de un plugin: `plugin:<editor>/<nombre>` (D-94).
const PLUGIN_PREFIX: &str = "plugin:";

/// Todos los cambios guardados, por sujeto.
#[derive(Debug, Clone, Default)]
pub struct Overrides {
    pub areas: HashMap<SubjectKey, Vec<(Area, Access)>>,
    /// (rango o cargo, plugin) → ver y usar.
    pub plugins: HashMap<(SubjectKey, String), Access>,
}

impl Overrides {
    pub fn of(&self, s: SubjectKey) -> &[(Area, Access)] {
        self.areas.get(&s).map_or(&[], Vec::as_slice)
    }

    /// Lo que un rango puede con un plugin (sin cambio: ver y usar).
    pub fn plugin(&self, s: SubjectKey, plugin_id: &str) -> Access {
        self.plugins
            .get(&(s, plugin_id.to_owned()))
            .copied()
            .unwrap_or(Access::ALL)
    }

    /// Plugins con algún cambio.
    pub fn plugin_ids(&self) -> impl Iterator<Item = &str> {
        self.plugins.keys().map(|(_, id)| id.as_str())
    }
}

pub async fn overrides(pool: &sqlx::SqlitePool) -> DbResult<Overrides> {
    let rows = sqlx::query!("SELECT subject, area, can_view, can_edit FROM permission_override")
        .fetch_all(pool)
        .await?;
    let mut out = Overrides::default();
    for r in rows {
        let Some(s) = SubjectKey::parse(&r.subject) else {
            continue;
        };
        let access = Access {
            view: r.can_view != 0,
            edit: r.can_edit != 0,
        };
        if let Some(plugin) = r.area.strip_prefix(PLUGIN_PREFIX) {
            out.plugins.insert((s, plugin.to_owned()), access);
        } else if let Some(a) = Area::parse(&r.area) {
            out.areas.entry(s).or_default().push((a, access));
        }
    }
    Ok(out)
}

/// Guarda ver/editar de un área para un rango o cargo.
pub async fn set(tx: &mut Tx<'_>, subject: SubjectKey, area: Area, access: Access) -> DbResult<()> {
    if subject == SubjectKey::Rank(0) {
        // El rango 0 es el GM: lo puede todo.
        return Err(DomainError::Forbidden.into());
    }
    let access = access.normalize(area);
    let key = subject.key();
    let area_s = area.as_str();
    let before = sqlx::query!(
        "SELECT can_view, can_edit FROM permission_override WHERE subject = ? AND area = ?",
        key,
        area_s
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .map(|r| json!({"area": area_s, "view": r.can_view != 0, "edit": r.can_edit != 0}));
    let (view, edit) = (i64::from(access.view), i64::from(access.edit));
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO permission_override (subject, area, can_view, can_edit, updated_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (subject, area) DO UPDATE SET can_view = excluded.can_view,
             can_edit = excluded.can_edit, updated_at = excluded.updated_at",
        key,
        area_s,
        view,
        edit,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = json!({"area": area_s, "view": access.view, "edit": access.edit});
    audit::record(
        tx,
        "permission.set",
        "permission",
        &key,
        before.as_ref(),
        Some(&after),
    )
    .await
}

/// Guarda ver/usar de un plugin para un rango.
pub async fn set_plugin(
    tx: &mut Tx<'_>,
    subject: SubjectKey,
    plugin_id: &str,
    access: Access,
) -> DbResult<()> {
    if !matches!(subject, SubjectKey::Rank(1..=9)) {
        // Los plugins van por rango; el 0 es el GM y lo puede todo.
        return Err(DomainError::Forbidden.into());
    }
    let access = access.normalize_plugin();
    let key = subject.key();
    let area = format!("{PLUGIN_PREFIX}{plugin_id}");
    let before = sqlx::query!(
        "SELECT can_view, can_edit FROM permission_override WHERE subject = ? AND area = ?",
        key,
        area
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .map(|r| json!({"plugin": plugin_id, "view": r.can_view != 0, "use": r.can_edit != 0}));
    let (view, edit) = (i64::from(access.view), i64::from(access.edit));
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO permission_override (subject, area, can_view, can_edit, updated_at)
         VALUES (?, ?, ?, ?, ?)
         ON CONFLICT (subject, area) DO UPDATE SET can_view = excluded.can_view,
             can_edit = excluded.can_edit, updated_at = excluded.updated_at",
        key,
        area,
        view,
        edit,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = json!({"plugin": plugin_id, "view": access.view, "use": access.edit});
    audit::record(
        tx,
        "permission.plugin.set",
        "permission",
        &key,
        before.as_ref(),
        Some(&after),
    )
    .await
}

/// Vuelve a dejar un plugin abierto a todos los rangos.
pub async fn reset_plugin(tx: &mut Tx<'_>, plugin_id: &str) -> DbResult<()> {
    let area = format!("{PLUGIN_PREFIX}{plugin_id}");
    let n = sqlx::query!("DELETE FROM permission_override WHERE area = ?", area)
        .execute(&mut *tx.tx)
        .await?
        .rows_affected();
    if n > 0 {
        audit::record(
            tx,
            "permission.plugin.reset",
            "permission",
            &area,
            Some(&json!({"changed_ranks": n})),
            None,
        )
        .await?;
    }
    Ok(())
}

/// Vuelve a los valores por defecto de un rango o cargo (las áreas de la web; los plugins
/// se restablecen desde su propia pestaña).
pub async fn reset(tx: &mut Tx<'_>, subject: SubjectKey) -> DbResult<()> {
    let key = subject.key();
    let n = sqlx::query!(
        "DELETE FROM permission_override WHERE subject = ? AND area NOT LIKE 'plugin:%'",
        key
    )
    .execute(&mut *tx.tx)
    .await?
    .rows_affected();
    if n > 0 {
        audit::record(
            tx,
            "permission.reset",
            "permission",
            &key,
            Some(&json!({"changed_areas": n})),
            None,
        )
        .await?;
    }
    Ok(())
}
