//! Construye el [`Principal`] de un usuario a partir de sus pjs, rangos y cargos.

use std::collections::HashMap;

use raidmgr_domain::permissions::Principal;
use raidmgr_domain::{GuildRole, MgmtRole};

use crate::DbResult;

/// Rango de cada rol (mayor = más permisos).
fn guild_rank(r: GuildRole) -> u8 {
    match r {
        GuildRole::Member => 0,
        GuildRole::Officer => 1,
        GuildRole::Gm => 2,
    }
}

fn mgmt_rank(r: MgmtRole) -> u8 {
    match r {
        MgmtRole::Member => 0,
        MgmtRole::Officer => 1,
        MgmtRole::Leader => 2,
    }
}

/// Permisos efectivos de un usuario. Solo cuentan sus pjs reclamados (aprobados) y en la guild.
pub async fn load(
    pool: &sqlx::SqlitePool,
    user_id: i64,
    is_developer: bool,
) -> DbResult<Principal> {
    let roles = sqlx::query_scalar!(
        "SELECT r.app_role FROM game_character c JOIN guild_rank r ON r.rank_index = c.guild_rank_index
         WHERE c.user_id = ? AND c.claim_status = 'approved' AND c.in_guild = 1",
        user_id
    )
    .fetch_all(pool)
    .await?;
    let mut guild_role = None;
    for r in roles {
        if let Ok(role) = r.parse::<GuildRole>()
            && guild_role.is_none_or(|g| guild_rank(role) > guild_rank(g))
        {
            guild_role = Some(role);
        }
    }
    // Un usuario con pjs aprobados en la guild y sin rango mapeado es miembro.
    if guild_role.is_none() {
        let n = sqlx::query_scalar!(
            "SELECT COUNT(*) FROM game_character WHERE user_id = ? AND claim_status = 'approved' AND in_guild = 1",
            user_id
        )
        .fetch_one(pool)
        .await?;
        if n > 0 {
            guild_role = Some(GuildRole::Member);
        }
    }
    let memberships = sqlx::query!(
        "SELECT m.roster_id, m.mgmt_role FROM roster_member m
         JOIN game_character c ON c.id = m.character_id
         JOIN roster r ON r.id = m.roster_id
         WHERE c.user_id = ? AND c.claim_status = 'approved' AND c.in_guild = 1
           AND m.left_at IS NULL AND r.archived_at IS NULL",
        user_id
    )
    .fetch_all(pool)
    .await?;
    let mut roster_roles: HashMap<i64, MgmtRole> = HashMap::new();
    for m in memberships {
        if let Ok(role) = m.mgmt_role.parse::<MgmtRole>() {
            let e = roster_roles.entry(m.roster_id).or_insert(role);
            if mgmt_rank(role) > mgmt_rank(*e) {
                *e = role;
            }
        }
    }
    Ok(Principal {
        user_id,
        is_developer,
        guild_role,
        roster_roles,
    })
}
