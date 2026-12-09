//! Construye el [`Principal`] de un usuario a partir de sus pjs, rangos y cargos.

use std::collections::HashMap;

use raidmgr_domain::permissions::{Access, AreaSet, Grants, Principal, Subject};
use raidmgr_domain::{GuildRole, MgmtRole};

use crate::DbResult;
use crate::permissions::{self, SubjectKey};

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
    let chars = sqlx::query!(
        "SELECT c.guild_rank_index, r.app_role AS \"app_role?\" FROM game_character c
         LEFT JOIN guild_rank r ON r.rank_index = c.guild_rank_index
         WHERE c.user_id = ? AND c.claim_status = 'approved' AND c.in_guild = 1",
        user_id
    )
    .fetch_all(pool)
    .await?;
    let overrides = permissions::overrides(pool).await?;
    let mut guild_role = None;
    let mut global = AreaSet::default();
    let mut ranks: Vec<SubjectKey> = Vec::new();
    // Algún pj en la guild sin rango (o ningún pj): los plugins no se le restringen.
    let mut unranked = chars.is_empty();
    for c in chars {
        // Un pj en la guild sin rango mapeado cuenta como miembro.
        let role = c
            .app_role
            .and_then(|r| r.parse::<GuildRole>().ok())
            .unwrap_or(GuildRole::Member);
        if guild_role.is_none_or(|g| guild_rank(role) > guild_rank(g)) {
            guild_role = Some(role);
        }
        match c.guild_rank_index {
            Some(i) => ranks.push(SubjectKey::Rank(i)),
            None => unranked = true,
        }
        let changes = c
            .guild_rank_index
            .map_or(&[][..], |i| overrides.of(SubjectKey::Rank(i)));
        global = global.union(AreaSet::resolve(Subject::Rank(role), changes));
    }
    // Plugins (D-94): la suma de sus rangos.
    let mut plugins: HashMap<String, Access> = HashMap::new();
    for id in overrides.plugin_ids() {
        if unranked || plugins.contains_key(id) {
            continue;
        }
        let access = ranks.iter().fold(Access::default(), |acc, r| {
            acc.union(overrides.plugin(*r, id))
        });
        plugins.insert(id.to_owned(), access);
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
        plugins,
        grants: Some(Grants {
            global,
            leader: AreaSet::resolve(
                Subject::RosterLeader,
                overrides.of(SubjectKey::RosterLeader),
            ),
            officer: AreaSet::resolve(
                Subject::RosterOfficer,
                overrides.of(SubjectKey::RosterOfficer),
            ),
        }),
    })
}
