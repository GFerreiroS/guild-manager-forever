//! Personajes: alta manual, reclamo, aprobación, salida de la guild y sincronización.

use raidmgr_domain::character::{lookup_key, normalize_name};
use raidmgr_domain::{ClaimStatus, DomainError, Region};
use serde::Serialize;
use serde_json::json;

use crate::{Change, DbResult, Tx, audit, guild, notifications, outbox};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct Character {
    pub id: i64,
    pub region: String,
    pub name: String,
    pub surname: String,
    pub lookup_key: String,
    pub blizzard_id: Option<i64>,
    pub class_id: Option<i64>,
    pub level: Option<i64>,
    pub user_id: Option<i64>,
    pub claim_status: String,
    pub claim_method: Option<String>,
    pub claimed_at: Option<i64>,
    pub in_guild: bool,
    pub guild_rank_index: Option<i64>,
    pub left_guild_at: Option<i64>,
    pub created_by: String,
    pub created_at: i64,
    pub updated_at: i64,
}

impl Character {
    pub fn display(&self) -> String {
        format!("{} {}", self.name, self.surname)
    }
    pub fn is_claimed(&self) -> bool {
        self.claim_status == ClaimStatus::Approved.as_str()
    }
}

macro_rules! select_character {
    ($where:literal $(, $arg:expr)*) => {
        sqlx::query_as!(
            Character,
            r#"SELECT id AS "id!", region, name, surname, lookup_key, blizzard_id, class_id, level, user_id,
                      claim_status, claim_method, claimed_at, in_guild AS "in_guild: bool", guild_rank_index,
                      left_guild_at, created_by, created_at, updated_at
               FROM game_character "# + $where
            $(, $arg)*
        )
    };
}

pub async fn get(pool: &sqlx::SqlitePool, id: i64) -> DbResult<Option<Character>> {
    Ok(select_character!("WHERE id = ?", id)
        .fetch_optional(pool)
        .await?)
}

async fn get_tx(tx: &mut Tx<'_>, id: i64) -> DbResult<Character> {
    select_character!("WHERE id = ?", id)
        .fetch_optional(&mut *tx.tx)
        .await?
        .ok_or_else(|| DomainError::NotFound.into())
}

pub async fn find(
    pool: &sqlx::SqlitePool,
    region: &str,
    name: &str,
    surname: &str,
) -> DbResult<Option<Character>> {
    let key = lookup_key(name, surname);
    Ok(
        select_character!("WHERE region = ? AND lookup_key = ?", region, key)
            .fetch_optional(pool)
            .await?,
    )
}

pub async fn by_blizzard_id(
    pool: &sqlx::SqlitePool,
    blizzard_id: i64,
) -> DbResult<Option<Character>> {
    Ok(select_character!("WHERE blizzard_id = ?", blizzard_id)
        .fetch_optional(pool)
        .await?)
}

pub async fn list_for_user(pool: &sqlx::SqlitePool, user_id: i64) -> DbResult<Vec<Character>> {
    Ok(
        select_character!("WHERE user_id = ? ORDER BY name, surname", user_id)
            .fetch_all(pool)
            .await?,
    )
}

/// Pjs con reclamo pendiente.
pub async fn pending_claims(pool: &sqlx::SqlitePool) -> DbResult<Vec<Character>> {
    Ok(
        select_character!("WHERE claim_status = 'pending' ORDER BY updated_at")
            .fetch_all(pool)
            .await?,
    )
}

/// Lista paginada por id (para plugins y administración).
pub async fn list(pool: &sqlx::SqlitePool, after_id: i64, limit: i64) -> DbResult<Vec<Character>> {
    Ok(
        select_character!("WHERE id > ? ORDER BY id LIMIT ?", after_id, limit)
            .fetch_all(pool)
            .await?,
    )
}

/// Pjs que siguen en la guild, por rango (los sin rango al final) y nombre.
pub async fn in_guild(pool: &sqlx::SqlitePool) -> DbResult<Vec<Character>> {
    Ok(select_character!(
        "WHERE in_guild = 1 ORDER BY guild_rank_index IS NULL, guild_rank_index, lookup_key"
    )
    .fetch_all(pool)
    .await?)
}

/// Pjs de la guild que no están en ningún roster de ese tamaño (candidatos para añadir).
/// Una sola consulta: con cientos de pjs, una por pj hacía lenta la página del roster.
pub async fn free_for_size(pool: &sqlx::SqlitePool, roster_size: i64) -> DbResult<Vec<Character>> {
    Ok(select_character!(
        "WHERE in_guild = 1 AND NOT EXISTS (
             SELECT 1 FROM roster_member m
             WHERE m.character_id = game_character.id AND m.left_at IS NULL AND m.roster_size = ?
         ) ORDER BY lookup_key",
        roster_size
    )
    .fetch_all(pool)
    .await?)
}

/// Búsqueda por nombre (prefijo de `lookup_key` o del apellido).
pub async fn search(
    pool: &sqlx::SqlitePool,
    q: &str,
    only_in_guild: bool,
    limit: i64,
) -> DbResult<Vec<Character>> {
    let q = q.trim().to_lowercase().replace(' ', "-");
    let clean = q.replace(['%', '_'], "");
    let like = format!("{clean}%");
    let like_surname = format!("%-{clean}%");
    let only = i64::from(only_in_guild);
    Ok(select_character!(
        "WHERE (lookup_key LIKE ? OR lookup_key LIKE ?) AND (? = 0 OR in_guild = 1) ORDER BY lookup_key LIMIT ?",
        like,
        like_surname,
        only,
        limit
    )
    .fetch_all(pool)
    .await?)
}

/// Datos de alta manual.
#[derive(Debug, Clone)]
pub struct NewCharacter {
    pub region: Region,
    pub name: String,
    pub surname: String,
    pub class_id: Option<i64>,
    pub level: Option<i64>,
    pub rank_index: Option<i64>,
}

async fn insert(
    tx: &mut Tx<'_>,
    c: NewCharacter,
    created_by: &str,
    user_id: Option<i64>,
    status: ClaimStatus,
) -> DbResult<Character> {
    let name = normalize_name("name", &c.name)?;
    let surname = normalize_name("surname", &c.surname)?;
    let key = lookup_key(&name, &surname);
    let region = c.region.as_str();
    let exists = sqlx::query_scalar!(
        "SELECT COUNT(*) FROM game_character WHERE region = ? AND lookup_key = ?",
        region,
        key
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    if exists > 0 {
        return Err(DomainError::CharacterExists.into());
    }
    if let Some(r) = c.rank_index {
        guild::ensure_rank(tx, r).await?;
    }
    let now = tx.now;
    let status_s = status.as_str();
    let id = sqlx::query_scalar!(
        r#"INSERT INTO game_character (region, name, surname, lookup_key, class_id, level, user_id, claim_status,
                                      guild_rank_index, created_by, created_at, updated_at)
           VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id AS "id!""#,
        region,
        name,
        surname,
        key,
        c.class_id,
        c.level,
        user_id,
        status_s,
        c.rank_index,
        created_by,
        now,
        now
    )
    .fetch_one(&mut *tx.tx)
    .await?;
    let ch = get_tx(tx, id).await?;
    audit::record(
        tx,
        "character.create",
        "character",
        id,
        None,
        Some(&json!(ch)),
    )
    .await?;
    outbox::emit(tx, "character.created", &json!({ "character_id": id })).await?;
    Ok(ch)
}

/// Alta manual por un oficial (pj que la API no ve: nivel < 10, sin logout…).
pub async fn create_manual(tx: &mut Tx<'_>, c: NewCharacter) -> DbResult<Character> {
    insert(tx, c, "officer", None, ClaimStatus::Unclaimed).await
}

/// Un usuario pide reclamar un pj. Si no existe, se crea pendiente de aprobación.
pub async fn request_claim(
    tx: &mut Tx<'_>,
    user_id: i64,
    region: Region,
    name: &str,
    surname: &str,
) -> DbResult<Character> {
    let key = lookup_key(name.trim(), surname.trim());
    let region_s = region.as_str();
    let existing = select_character!("WHERE region = ? AND lookup_key = ?", region_s, key)
        .fetch_optional(&mut *tx.tx)
        .await?;
    let Some(ch) = existing else {
        let nc = NewCharacter {
            region,
            name: name.into(),
            surname: surname.into(),
            class_id: None,
            level: None,
            rank_index: None,
        };
        let ch = insert(tx, nc, "claim", Some(user_id), ClaimStatus::Pending).await?;
        audit::record(
            tx,
            "character.claim.request",
            "character",
            ch.id,
            None,
            Some(&json!({ "user_id": user_id })),
        )
        .await?;
        return Ok(ch);
    };
    if ch.claim_status != ClaimStatus::Unclaimed.as_str() {
        return Err(DomainError::CharacterAlreadyClaimed.into());
    }
    let now = tx.now;
    sqlx::query!(
        "UPDATE game_character SET user_id = ?, claim_status = 'pending', updated_at = ? WHERE id = ?",
        user_id,
        now,
        ch.id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "character.claim.request",
        "character",
        ch.id,
        Some(&json!({ "claim_status": ch.claim_status })),
        Some(&json!({ "user_id": user_id, "claim_status": "pending" })),
    )
    .await?;
    get_tx(tx, ch.id).await
}

/// Un oficial aprueba un reclamo pendiente.
pub async fn approve_claim(tx: &mut Tx<'_>, character_id: i64) -> DbResult<()> {
    let ch = get_tx(tx, character_id).await?;
    let Some(user_id) = ch
        .user_id
        .filter(|_| ch.claim_status == ClaimStatus::Pending.as_str())
    else {
        return Err(DomainError::InvalidValue {
            field: "claim_status",
            value: ch.claim_status,
        }
        .into());
    };
    let now = tx.now;
    sqlx::query!(
        "UPDATE game_character SET claim_status = 'approved', claim_method = 'officer', claimed_at = ?, updated_at = ? WHERE id = ?",
        now,
        now,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "character.claim.approve",
        "character",
        character_id,
        Some(&json!({ "claim_status": "pending" })),
        Some(&json!({ "claim_status": "approved", "user_id": user_id })),
    )
    .await?;
    outbox::emit(
        tx,
        "character.claimed",
        &json!({ "character_id": character_id, "user_id": user_id }),
    )
    .await?;
    notifications::notify(
        tx,
        user_id,
        "notif-claim-approved",
        &json!({ "character": ch.display() }),
        Some("/characters"),
    )
    .await?;
    Ok(())
}

/// Un oficial rechaza un reclamo pendiente: el pj vuelve a estar sin reclamar.
pub async fn reject_claim(tx: &mut Tx<'_>, character_id: i64) -> DbResult<()> {
    let ch = get_tx(tx, character_id).await?;
    let Some(user_id) = ch
        .user_id
        .filter(|_| ch.claim_status == ClaimStatus::Pending.as_str())
    else {
        return Err(DomainError::InvalidValue {
            field: "claim_status",
            value: ch.claim_status,
        }
        .into());
    };
    let now = tx.now;
    sqlx::query!(
        "UPDATE game_character SET user_id = NULL, claim_status = 'unclaimed', updated_at = ? WHERE id = ?",
        now,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "character.claim.reject",
        "character",
        character_id,
        Some(&json!({ "claim_status": "pending", "user_id": user_id })),
        Some(&json!({ "claim_status": "unclaimed" })),
    )
    .await?;
    notifications::notify(
        tx,
        user_id,
        "notif-claim-rejected",
        &json!({ "character": ch.display() }),
        Some("/characters"),
    )
    .await?;
    Ok(())
}

/// Reclamo automático (la cuenta de Battle.net lista el pj). Solo pjs sin reclamar.
pub async fn claim_bnet(tx: &mut Tx<'_>, user_id: i64, character_id: i64) -> DbResult<bool> {
    let ch = get_tx(tx, character_id).await?;
    let pending_mine =
        ch.claim_status == ClaimStatus::Pending.as_str() && ch.user_id == Some(user_id);
    if ch.claim_status != ClaimStatus::Unclaimed.as_str() && !pending_mine {
        return Ok(false);
    }
    let now = tx.now;
    sqlx::query!(
        "UPDATE game_character SET user_id = ?, claim_status = 'approved', claim_method = 'bnet', claimed_at = ?, updated_at = ? WHERE id = ?",
        user_id,
        now,
        now,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "character.claim.bnet",
        "character",
        character_id,
        Some(&json!({ "claim_status": ch.claim_status })),
        Some(&json!({ "claim_status": "approved", "user_id": user_id })),
    )
    .await?;
    outbox::emit(
        tx,
        "character.claimed",
        &json!({ "character_id": character_id, "user_id": user_id }),
    )
    .await?;
    Ok(true)
}

/// Cambia el rango de un pj (a mano, sin plugin de sincronización).
pub async fn set_rank(tx: &mut Tx<'_>, character_id: i64, rank_index: Option<i64>) -> DbResult<()> {
    let ch = get_tx(tx, character_id).await?;
    if let Some(r) = rank_index {
        guild::ensure_rank(tx, r).await?;
    }
    let now = tx.now;
    sqlx::query!(
        "UPDATE game_character SET guild_rank_index = ?, updated_at = ? WHERE id = ?",
        rank_index,
        now,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "character.rank",
        "character",
        character_id,
        Some(&json!({ "guild_rank_index": ch.guild_rank_index })),
        Some(&json!({ "guild_rank_index": rank_index })),
    )
    .await?;
    Ok(())
}

/// El pj sale de la guild: se cierran sus pertenencias, se retiran sus sign-ups y plazas futuras.
/// El historial queda (invariante 26).
pub async fn mark_left_guild(tx: &mut Tx<'_>, character_id: i64) -> DbResult<()> {
    let ch = get_tx(tx, character_id).await?;
    if !ch.in_guild {
        return Ok(());
    }
    let now = tx.now;
    sqlx::query!(
        "UPDATE game_character SET in_guild = 0, left_guild_at = ?, updated_at = ? WHERE id = ?",
        now,
        now,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let memberships = sqlx::query!(
        "SELECT roster_id, mgmt_role FROM roster_member WHERE character_id = ? AND left_at IS NULL",
        character_id
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "UPDATE roster_member SET left_at = ?, left_reason = 'left_guild' WHERE character_id = ? AND left_at IS NULL",
        now,
        character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let future_events = sqlx::query_scalar!(
        r#"SELECT e.id AS "id!" FROM raid_event e JOIN signup s ON s.event_id = e.id
           WHERE s.character_id = ? AND e.starts_at > ? AND s.withdrawn_at IS NULL"#,
        character_id,
        now
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "UPDATE signup SET withdrawn_at = ? WHERE character_id = ? AND withdrawn_at IS NULL
           AND event_id IN (SELECT id FROM raid_event WHERE starts_at > ?)",
        now,
        character_id,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    let future_slots = sqlx::query_scalar!(
        r#"SELECT l.event_id AS "id!" FROM lineup_slot l JOIN raid_event e ON e.id = l.event_id
           WHERE l.character_id = ? AND l.removed_at IS NULL AND e.starts_at > ?"#,
        character_id,
        now
    )
    .fetch_all(&mut *tx.tx)
    .await?;
    sqlx::query!(
        "UPDATE lineup_slot SET removed_at = ? WHERE character_id = ? AND removed_at IS NULL
           AND event_id IN (SELECT id FROM raid_event WHERE starts_at > ?)",
        now,
        character_id,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "character.left_guild",
        "character",
        character_id,
        Some(&json!({ "in_guild": true })),
        Some(&json!({ "in_guild": false, "left_guild_at": now })),
    )
    .await?;
    outbox::emit(
        tx,
        "character.left_guild",
        &json!({ "character_id": character_id }),
    )
    .await?;
    for m in memberships {
        outbox::emit(
            tx,
            "roster_member.left",
            &json!({ "roster_id": m.roster_id, "character_id": character_id }),
        )
        .await?;
        tx.pending.touch(Change::Roster(m.roster_id));
        if m.mgmt_role == "leader" {
            crate::rosters::leader_vacant(tx, m.roster_id).await?;
        }
    }
    for e in future_events.into_iter().chain(future_slots) {
        tx.pending.touch(Change::Event(e));
    }
    Ok(())
}

/// Miembro visto en el roster de la guild (plugin de sincronización).
#[derive(Debug, Clone)]
pub struct GuildMemberSync {
    pub region: Region,
    pub name: String,
    pub surname: String,
    pub blizzard_id: Option<i64>,
    pub class_id: Option<i64>,
    pub level: Option<i64>,
    pub rank_index: i64,
}

/// Alta o actualización de un miembro sincronizado. Si había salido y vuelve, se reactiva.
pub async fn sync_guild_member(tx: &mut Tx<'_>, m: GuildMemberSync) -> DbResult<i64> {
    guild::ensure_rank(tx, m.rank_index).await?;
    let name = normalize_name("name", &m.name)?;
    let surname = normalize_name("surname", &m.surname)?;
    let key = lookup_key(&name, &surname);
    let region = m.region.as_str();
    let existing = match m.blizzard_id {
        Some(bid) => {
            select_character!("WHERE blizzard_id = ?", bid)
                .fetch_optional(&mut *tx.tx)
                .await?
        }
        None => None,
    };
    let existing = match existing {
        Some(c) => Some(c),
        None => {
            select_character!("WHERE region = ? AND lookup_key = ?", region, key)
                .fetch_optional(&mut *tx.tx)
                .await?
        }
    };
    let now = tx.now;
    let Some(c) = existing else {
        let id = sqlx::query_scalar!(
            r#"INSERT INTO game_character (region, name, surname, lookup_key, blizzard_id, class_id, level,
                                          guild_rank_index, created_by, created_at, updated_at)
               VALUES (?, ?, ?, ?, ?, ?, ?, ?, 'sync', ?, ?) RETURNING id AS "id!""#,
            region,
            name,
            surname,
            key,
            m.blizzard_id,
            m.class_id,
            m.level,
            m.rank_index,
            now,
            now
        )
        .fetch_one(&mut *tx.tx)
        .await?;
        let ch = get_tx(tx, id).await?;
        audit::record(
            tx,
            "character.sync",
            "character",
            id,
            None,
            Some(&json!(ch)),
        )
        .await?;
        outbox::emit(tx, "character.created", &json!({ "character_id": id })).await?;
        return Ok(id);
    };
    sqlx::query!(
        "UPDATE game_character SET name = ?, surname = ?, lookup_key = ?, blizzard_id = COALESCE(?, blizzard_id),
                class_id = COALESCE(?, class_id), level = COALESCE(?, level), guild_rank_index = ?,
                in_guild = 1, left_guild_at = NULL, updated_at = ?
         WHERE id = ?",
        name,
        surname,
        key,
        m.blizzard_id,
        m.class_id,
        m.level,
        m.rank_index,
        now,
        c.id
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = get_tx(tx, c.id).await?;
    if after
        != (Character {
            updated_at: after.updated_at,
            ..c.clone()
        })
    {
        audit::record(
            tx,
            "character.sync",
            "character",
            c.id,
            Some(&json!(c)),
            Some(&json!(after)),
        )
        .await?;
    }
    Ok(c.id)
}

/// Perfil actualizado por un plugin.
#[derive(Debug, Clone, Default)]
pub struct ProfileUpdate {
    pub character_id: i64,
    pub blizzard_id: Option<i64>,
    pub name: Option<String>,
    pub surname: Option<String>,
    pub class_id: Option<i64>,
    pub level: Option<i64>,
}

pub async fn update_profile(tx: &mut Tx<'_>, p: ProfileUpdate) -> DbResult<()> {
    let c = get_tx(tx, p.character_id).await?;
    let name = match &p.name {
        Some(n) => normalize_name("name", n)?,
        None => c.name.clone(),
    };
    let surname = match &p.surname {
        Some(n) => normalize_name("surname", n)?,
        None => c.surname.clone(),
    };
    let key = lookup_key(&name, &surname);
    let now = tx.now;
    sqlx::query!(
        "UPDATE game_character SET name = ?, surname = ?, lookup_key = ?, blizzard_id = COALESCE(?, blizzard_id),
                class_id = COALESCE(?, class_id), level = COALESCE(?, level), updated_at = ?
         WHERE id = ?",
        name,
        surname,
        key,
        p.blizzard_id,
        p.class_id,
        p.level,
        now,
        p.character_id
    )
    .execute(&mut *tx.tx)
    .await?;
    let after = get_tx(tx, p.character_id).await?;
    audit::record(
        tx,
        "character.profile",
        "character",
        p.character_id,
        Some(&json!(c)),
        Some(&json!(after)),
    )
    .await?;
    Ok(())
}

/// Pjs reclamados de un usuario que siguen en la guild.
pub async fn claimed_in_guild(pool: &sqlx::SqlitePool, user_id: i64) -> DbResult<Vec<Character>> {
    Ok(select_character!(
        "WHERE user_id = ? AND claim_status = 'approved' AND in_guild = 1 ORDER BY name",
        user_id
    )
    .fetch_all(pool)
    .await?)
}

/// Imagen guardada de un personaje.
#[derive(Debug, Clone)]
pub struct Portrait {
    pub mime: String,
    pub data: Vec<u8>,
    pub sha256: String,
}

/// Guarda la imagen de un pj. Solo escribe (y audita) si cambió; devuelve si cambió.
pub async fn set_portrait(
    tx: &mut Tx<'_>,
    character_id: i64,
    kind: raidmgr_domain::PortraitKind,
    data: &[u8],
) -> DbResult<bool> {
    use sha2::{Digest, Sha256};

    let mime = raidmgr_domain::character::portrait_mime(data)?;
    get_tx(tx, character_id).await?;
    let kind = kind.as_str();
    let sha = hex::encode(Sha256::digest(data));
    let before = sqlx::query_scalar!(
        "SELECT sha256 FROM character_portrait WHERE character_id = ? AND kind = ?",
        character_id,
        kind
    )
    .fetch_optional(&mut *tx.tx)
    .await?;
    if before.as_deref() == Some(sha.as_str()) {
        return Ok(false);
    }
    let now = tx.now;
    sqlx::query!(
        "INSERT INTO character_portrait (character_id, kind, mime, data, sha256, updated_at)
         VALUES (?, ?, ?, ?, ?, ?)
         ON CONFLICT (character_id, kind)
         DO UPDATE SET mime = excluded.mime, data = excluded.data, sha256 = excluded.sha256,
                       updated_at = excluded.updated_at",
        character_id,
        kind,
        mime,
        data,
        sha,
        now
    )
    .execute(&mut *tx.tx)
    .await?;
    audit::record(
        tx,
        "character.portrait",
        "character",
        character_id,
        before
            .map(|b| json!({ "kind": kind, "sha256": b }))
            .as_ref(),
        Some(&json!({ "kind": kind, "sha256": sha, "bytes": data.len() })),
    )
    .await?;
    Ok(true)
}

/// Imagen de un pj, si la hay.
pub async fn portrait(
    pool: &sqlx::SqlitePool,
    character_id: i64,
    kind: raidmgr_domain::PortraitKind,
) -> DbResult<Option<Portrait>> {
    let kind = kind.as_str();
    Ok(sqlx::query_as!(
        Portrait,
        "SELECT mime, data, sha256 FROM character_portrait WHERE character_id = ? AND kind = ?",
        character_id,
        kind
    )
    .fetch_optional(pool)
    .await?)
}
