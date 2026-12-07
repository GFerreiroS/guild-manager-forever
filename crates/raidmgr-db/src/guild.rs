//! Ajustes de la guild y mapeo de rangos.

use raidmgr_domain::{DomainError, GuildRole, LOCALES, Region, schedule};
use serde::Serialize;
use serde_json::json;

use crate::{DbResult, Tx, audit};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GuildSettings {
    pub region: String,
    pub guild_slug: String,
    pub guild_name: String,
    pub ruleset_id: Option<i64>,
    pub timezone: String,
    pub default_locale: String,
    pub updated_at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct GuildRank {
    pub rank_index: i64,
    pub name: String,
    pub app_role: String,
}

pub async fn settings(pool: &sqlx::SqlitePool) -> DbResult<Option<GuildSettings>> {
    Ok(sqlx::query_as!(
        GuildSettings,
        "SELECT region, guild_slug, guild_name, ruleset_id, timezone, default_locale, updated_at
         FROM guild_settings WHERE id = 1"
    )
    .fetch_optional(pool)
    .await?)
}

/// Datos que edita el GM.
#[derive(Debug, Clone)]
pub struct SettingsInput {
    pub region: String,
    pub guild_slug: String,
    pub guild_name: String,
    pub ruleset_id: Option<i64>,
    pub timezone: String,
    pub default_locale: String,
}

pub async fn save_settings(tx: &mut Tx<'_>, input: SettingsInput) -> DbResult<GuildSettings> {
    let region: Region = input.region.parse()?;
    schedule::timezone(&input.timezone)?;
    if !LOCALES.contains(&input.default_locale.as_str()) {
        return Err(DomainError::InvalidValue {
            field: "locale",
            value: input.default_locale,
        }
        .into());
    }
    let name = input.guild_name.trim();
    let slug = input.guild_slug.trim().to_lowercase();
    if name.is_empty() {
        return Err(DomainError::Required("guild_name").into());
    }
    if slug.is_empty() {
        return Err(DomainError::Required("guild_slug").into());
    }
    let before = settings_tx(tx).await?;
    let region = region.as_str();
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO guild_settings (id, region, guild_slug, guild_name, ruleset_id, timezone, default_locale, updated_at)
         VALUES (1, ?, ?, ?, ?, ?, ?, ?)
         ON CONFLICT (id) DO UPDATE SET region = excluded.region, guild_slug = excluded.guild_slug,
           guild_name = excluded.guild_name, ruleset_id = excluded.ruleset_id, timezone = excluded.timezone,
           default_locale = excluded.default_locale, updated_at = excluded.updated_at",
        region,
        slug,
        name,
        input.ruleset_id,
        input.timezone,
        input.default_locale,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = settings_tx(tx).await?.ok_or(DomainError::NotFound)?;
    audit::record(
        tx,
        "guild.settings.update",
        "guild",
        1,
        before.map(|b| json!(b)).as_ref(),
        Some(&json!(after)),
    )
    .await?;
    Ok(after)
}

async fn settings_tx(tx: &mut Tx<'_>) -> DbResult<Option<GuildSettings>> {
    Ok(sqlx::query_as!(
        GuildSettings,
        "SELECT region, guild_slug, guild_name, ruleset_id, timezone, default_locale, updated_at
         FROM guild_settings WHERE id = 1"
    )
    .fetch_optional(&mut *tx.tx)
    .await?)
}

pub async fn ranks(pool: &sqlx::SqlitePool) -> DbResult<Vec<GuildRank>> {
    Ok(sqlx::query_as!(
        GuildRank,
        "SELECT rank_index, name, app_role FROM guild_rank ORDER BY rank_index"
    )
    .fetch_all(pool)
    .await?)
}

/// Crea o cambia el mapeo de un rango.
pub async fn set_rank(
    tx: &mut Tx<'_>,
    rank_index: i64,
    name: &str,
    role: GuildRole,
) -> DbResult<()> {
    if !(0..=9).contains(&rank_index) {
        return Err(DomainError::InvalidValue {
            field: "rank_index",
            value: rank_index.to_string(),
        }
        .into());
    }
    let name = name.trim();
    if name.is_empty() {
        return Err(DomainError::Required("name").into());
    }
    let before = sqlx::query_as!(
        GuildRank,
        "SELECT rank_index, name, app_role FROM guild_rank WHERE rank_index = ?",
        rank_index
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    let role_s = role.as_str();
    sqlx::query!(
        "INSERT INTO guild_rank (rank_index, name, app_role) VALUES (?, ?, ?)
         ON CONFLICT (rank_index) DO UPDATE SET name = excluded.name, app_role = excluded.app_role",
        rank_index,
        name,
        role_s
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = GuildRank {
        rank_index,
        name: name.to_owned(),
        app_role: role_s.to_owned(),
    };
    audit::record(
        tx,
        "guild.rank.set",
        "guild_rank",
        rank_index,
        before.map(|b| json!(b)).as_ref(),
        Some(&json!(after)),
    )
    .await?;
    Ok(())
}

/// Asegura que existe un rango (los plugins de sincronización pueden ver rangos nuevos).
/// Un rango desconocido se crea como `member`: dar permisos es decisión del GM.
pub async fn ensure_rank(tx: &mut Tx<'_>, rank_index: i64) -> DbResult<()> {
    let exists = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM guild_rank WHERE rank_index = ?",
        rank_index
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    if exists == 0 {
        let name = format!("#{rank_index}");
        let role = if rank_index == 0 {
            GuildRole::Gm
        } else {
            GuildRole::Member
        };
        // El rango 0 es siempre el GM en WoW.
        set_rank(tx, rank_index, &name, role).await?;
    }
    Ok(())
}
