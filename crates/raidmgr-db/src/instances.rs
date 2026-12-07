//! Instancias, bosses y lockouts. Se configuran a mano: el `journal-instance` de la API de
//! Forever está vacío.

use raidmgr_domain::lockout::{InstanceReset, has_lockout, lockout_scope, period_start};
use raidmgr_domain::{DomainError, LockoutSource};
use serde::Serialize;
use serde_json::json;

use crate::{DbResult, Tx, audit, outbox};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Instance {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub reset_period_days: i64,
    pub reset_anchor_at: i64,
    pub lockout_group: Option<String>,
    pub active: bool,
}

impl Instance {
    pub fn reset(&self) -> InstanceReset {
        InstanceReset {
            id: self.id,
            reset_period_days: self.reset_period_days as u32,
            reset_anchor_at: self.reset_anchor_at,
            lockout_group: self.lockout_group.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Boss {
    pub id: i64,
    pub instance_id: i64,
    pub name: String,
    pub ordinal: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct LockoutKill {
    pub character_id: i64,
    pub boss_id: i64,
    pub boss_name: String,
    pub instance_id: i64,
    pub period_start_at: i64,
    pub source: String,
    pub killed_at: Option<i64>,
    pub observed_at: i64,
}

pub async fn list(pool: &sqlx::SqlitePool) -> DbResult<Vec<Instance>> {
    Ok(sqlx::query_as!(
        Instance,
        r#"SELECT id AS "id!", name, size, reset_period_days, reset_anchor_at, lockout_group, active AS "active: bool"
           FROM instance ORDER BY size, name"#
    )
    .fetch_all(pool)
    .await?)
}

pub async fn get(pool: &sqlx::SqlitePool, id: i64) -> DbResult<Option<Instance>> {
    Ok(sqlx::query_as!(
        Instance,
        r#"SELECT id AS "id!", name, size, reset_period_days, reset_anchor_at, lockout_group, active AS "active: bool"
           FROM instance WHERE id = ?"#,
        id
    )
    .fetch_optional(pool)
    .await?)
}

pub async fn bosses(pool: &sqlx::SqlitePool, instance_id: i64) -> DbResult<Vec<Boss>> {
    Ok(sqlx::query_as!(
        Boss,
        "SELECT id, instance_id, name, ordinal FROM boss WHERE instance_id = ? ORDER BY ordinal",
        instance_id
    )
    .fetch_all(pool)
    .await?)
}

pub async fn get_boss(pool: &sqlx::SqlitePool, boss_id: i64) -> DbResult<Option<Boss>> {
    Ok(sqlx::query_as!(
        Boss,
        "SELECT id, instance_id, name, ordinal FROM boss WHERE id = ?",
        boss_id
    )
    .fetch_optional(pool)
    .await?)
}

/// Datos editables de una instancia.
#[derive(Debug, Clone)]
pub struct InstanceInput {
    pub name: String,
    pub size: i64,
    pub reset_period_days: i64,
    pub reset_anchor_at: i64,
    pub lockout_group: Option<String>,
    pub active: bool,
}

fn validate(i: &mut InstanceInput) -> DbResult<()> {
    i.name = i.name.trim().to_owned();
    if i.name.is_empty() {
        return Err(DomainError::Required("name").into());
    }
    if i.size <= 0 {
        return Err(DomainError::InvalidValue {
            field: "size",
            value: i.size.to_string(),
        }
        .into());
    }
    if i.reset_period_days <= 0 {
        return Err(DomainError::InvalidValue {
            field: "reset_period_days",
            value: i.reset_period_days.to_string(),
        }
        .into());
    }
    i.lockout_group = i
        .lockout_group
        .take()
        .map(|g| g.trim().to_owned())
        .filter(|g| !g.is_empty());
    Ok(())
}

pub async fn save(tx: &mut Tx<'_>, id: Option<i64>, mut input: InstanceInput) -> DbResult<i64> {
    validate(&mut input)?;
    let active = i64::from(input.active);
    let before = match id {
        Some(id) => Some(
            sqlx::query_as!(
                Instance,
                r#"SELECT id AS "id!", name, size, reset_period_days, reset_anchor_at, lockout_group, active AS "active: bool"
                   FROM instance WHERE id = ?"#,
                id
            )
            .fetch_optional(&mut *tx.tx)
            .await?
            .ok_or(DomainError::NotFound)?,
        ),
        None => None,
    };
    let id = if let Some(id) = id {
        sqlx::query!(
            "UPDATE instance SET name = ?, size = ?, reset_period_days = ?, reset_anchor_at = ?, lockout_group = ?, active = ? WHERE id = ?",
            input.name,
            input.size,
            input.reset_period_days,
            input.reset_anchor_at,
            input.lockout_group,
            active,
            id
        )
        .execute(&mut *tx.tx)
        .await?;
        id
    } else {
        sqlx::query_scalar!(
            r#"INSERT INTO instance (name, size, reset_period_days, reset_anchor_at, lockout_group, active)
               VALUES (?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
            input.name,
            input.size,
            input.reset_period_days,
            input.reset_anchor_at,
            input.lockout_group,
            active
        )
        .fetch_one(&mut *tx.tx)
        .await?
    };
    let after = json!({ "name": input.name, "size": input.size, "reset_period_days": input.reset_period_days,
                        "reset_anchor_at": input.reset_anchor_at, "lockout_group": input.lockout_group, "active": input.active });
    audit::record(
        tx,
        if before.is_some() {
            "instance.update"
        } else {
            "instance.create"
        },
        "instance",
        id,
        before.map(|b| json!(b)).as_ref(),
        Some(&after),
    )
    .await?;
    Ok(id)
}

/// Crea o renombra un boss (por orden).
pub async fn save_boss(
    tx: &mut Tx<'_>,
    instance_id: i64,
    ordinal: i64,
    name: &str,
) -> DbResult<()> {
    let name = name.trim();
    if name.is_empty() {
        return Err(DomainError::Required("name").into());
    }
    if ordinal <= 0 {
        return Err(DomainError::InvalidValue {
            field: "ordinal",
            value: ordinal.to_string(),
        }
        .into());
    }
    let before = sqlx::query_scalar!(
        "SELECT name FROM boss WHERE instance_id = ? AND ordinal = ?",
        instance_id,
        ordinal
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "INSERT INTO boss (instance_id, name, ordinal) VALUES (?, ?, ?)
         ON CONFLICT (instance_id, ordinal) DO UPDATE SET name = excluded.name",
        instance_id,
        name,
        ordinal
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "boss.save",
        "instance",
        instance_id,
        before
            .map(|b| json!({ "ordinal": ordinal, "name": b }))
            .as_ref(),
        Some(&json!({ "ordinal": ordinal, "name": name })),
    )
    .await?;
    Ok(())
}

/// Raids conocidas de Forever (docs/11-forever-referencia.md), como datos de ejemplo editables.
/// Los nombres de bosses de Barrow Deeps y Hyjal Summit no son públicos: se crean genéricos.
pub async fn seed_forever(tx: &mut Tx<'_>) -> DbResult<bool> {
    // Miércoles 9 de diciembre de 2026, 04:00 UTC (reset semanal previsto en Europa).
    const ANCHOR: i64 = 1_796_788_800_000;
    let n = sqlx::query_scalar!("SELECT COUNT(*) FROM instance")
        .fetch_one(&mut *tx.tx)
        .await?;
    if n > 0 {
        return Ok(false);
    }
    for (name, size, bosses) in [
        ("Barrow Deeps", 10, 8),
        ("Hyjal Summit", 20, 13),
        ("Onyxia's Lair", 40, 1),
    ] {
        let id = save(
            tx,
            None,
            InstanceInput {
                name: name.to_owned(),
                size,
                reset_period_days: 7,
                reset_anchor_at: ANCHOR,
                lockout_group: None,
                active: true,
            },
        )
        .await?;
        for i in 1..=bosses {
            let boss = if bosses == 1 {
                "Onyxia".to_owned()
            } else {
                format!("Boss {i}")
            };
            save_boss(tx, id, i, &boss).await?;
        }
    }
    Ok(true)
}

async fn resets(pool: &sqlx::SqlitePool) -> DbResult<Vec<InstanceReset>> {
    Ok(list(pool).await?.iter().map(Instance::reset).collect())
}

/// ¿Tiene el pj lockout de la instancia (o de su grupo) en el periodo actual?
pub async fn character_has_lockout(
    pool: &sqlx::SqlitePool,
    character_id: i64,
    instance_id: i64,
    now: i64,
) -> DbResult<bool> {
    let all = resets(pool).await?;
    let Some(target) = all.iter().find(|i| i.id == instance_id) else {
        return Err(DomainError::NotFound.into());
    };
    let scope = lockout_scope(target, &all, now);
    let kills = kills_for(pool, character_id).await?;
    Ok(has_lockout(&scope, &kills))
}

/// `(instancia, inicio de periodo)` de las muertes registradas de un pj.
async fn kills_for(pool: &sqlx::SqlitePool, character_id: i64) -> DbResult<Vec<(i64, i64)>> {
    let rows = sqlx::query!(
        "SELECT b.instance_id, k.period_start_at FROM lockout_kill k JOIN boss b ON b.id = k.boss_id WHERE k.character_id = ?",
        character_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|r| (r.instance_id, r.period_start_at))
        .collect())
}

/// Ids de pjs (de la lista) con lockout de la instancia en el periodo actual.
pub async fn locked_characters(
    pool: &sqlx::SqlitePool,
    instance_id: i64,
    now: i64,
) -> DbResult<Vec<i64>> {
    let all = resets(pool).await?;
    let Some(target) = all.iter().find(|i| i.id == instance_id) else {
        return Ok(Vec::new());
    };
    let scope = lockout_scope(target, &all, now);
    let rows = sqlx::query!(
        "SELECT DISTINCT k.character_id, b.instance_id, k.period_start_at FROM lockout_kill k JOIN boss b ON b.id = k.boss_id"
    )
    .fetch_all(pool)
    .await?;
    let mut out: Vec<i64> = rows
        .into_iter()
        .filter(|r| scope.contains(&(r.instance_id, r.period_start_at)))
        .map(|r| r.character_id)
        .collect();
    out.sort_unstable();
    out.dedup();
    Ok(out)
}

/// Lockouts del periodo actual de un pj para una instancia y su grupo.
pub async fn current_lockouts(
    pool: &sqlx::SqlitePool,
    character_id: i64,
    instance_id: i64,
    now: i64,
) -> DbResult<Vec<LockoutKill>> {
    let all = resets(pool).await?;
    let Some(target) = all.iter().find(|i| i.id == instance_id) else {
        return Err(DomainError::NotFound.into());
    };
    let scope = lockout_scope(target, &all, now);
    let rows = sqlx::query_as!(
        LockoutKill,
        "SELECT k.character_id, k.boss_id, b.name AS boss_name, b.instance_id, k.period_start_at, k.source, k.killed_at, k.observed_at
         FROM lockout_kill k JOIN boss b ON b.id = k.boss_id WHERE k.character_id = ? ORDER BY b.instance_id, b.ordinal",
        character_id
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .filter(|k| scope.contains(&(k.instance_id, k.period_start_at)))
        .collect())
}

/// Registra un boss muerto. El periodo se calcula con el instante de la muerte (o ahora).
pub async fn record_kill(
    tx: &mut Tx<'_>,
    character_id: i64,
    boss_id: i64,
    source: LockoutSource,
    killed_at: Option<i64>,
) -> DbResult<()> {
    let inst = sqlx::query!(
        "SELECT i.id, i.reset_period_days, i.reset_anchor_at FROM boss b JOIN instance i ON i.id = b.instance_id WHERE b.id = ?",
        boss_id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    let at = killed_at.unwrap_or(tx.now);
    let start = period_start(inst.reset_anchor_at, inst.reset_period_days as u32, at);
    let src = source.as_str();
    let now = tx.now;
    let r = sqlx::query!(
        "INSERT INTO lockout_kill (character_id, boss_id, period_start_at, source, killed_at, observed_at)
         VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
        character_id,
        boss_id,
        start,
        src,
        killed_at,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    if r.rows_affected() > 0 {
        let after = json!({ "character_id": character_id, "boss_id": boss_id, "period_start_at": start, "source": src, "killed_at": killed_at });
        audit::record(
            tx,
            "lockout.record",
            "character",
            character_id,
            None,
            Some(&after),
        )
        .await?;
        outbox::emit(
            tx,
            "lockout.recorded",
            &json!({ "character_id": character_id, "boss_id": boss_id, "instance_id": inst.id }),
        )
        .await?;
    }
    Ok(())
}

/// Igual que [`character_has_lockout`], dentro de una transacción de escritura.
pub(crate) async fn locked_in_tx(
    tx: &mut Tx<'_>,
    instance_id: i64,
    character_id: i64,
) -> DbResult<bool> {
    let all = sqlx::query!(
        r#"SELECT id AS "id!", reset_period_days, reset_anchor_at, lockout_group FROM instance"#
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    let resets: Vec<_> = all
        .into_iter()
        .map(|i| raidmgr_domain::lockout::InstanceReset {
            id: i.id,
            reset_period_days: i.reset_period_days as u32,
            reset_anchor_at: i.reset_anchor_at,
            lockout_group: i.lockout_group,
        })
        .collect();
    let target = resets
        .iter()
        .find(|i| i.id == instance_id)
        .cloned()
        .ok_or(DomainError::NotFound)?;
    let scope = raidmgr_domain::lockout::lockout_scope(&target, &resets, tx.now);
    let kills = sqlx::query!(
        "SELECT b.instance_id, k.period_start_at FROM lockout_kill k JOIN boss b ON b.id = k.boss_id WHERE k.character_id = ?",
        character_id
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    let kills: Vec<(i64, i64)> = kills
        .into_iter()
        .map(|k| (k.instance_id, k.period_start_at))
        .collect();
    Ok(raidmgr_domain::lockout::has_lockout(&scope, &kills))
}
