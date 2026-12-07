//! Escrituras de los plugins (`domain-write`): las mismas reglas y la misma auditoría que las de
//! un usuario. Se aplican al momento (concesión **directo**) o se guardan como propuesta
//! (**proponer**) y se aplican cuando una persona la acepta.

use raidmgr_db::characters::{GuildMemberSync, ProfileUpdate};
use raidmgr_db::{
    DbResult, Tx, characters, events, instances, lineup, notifications, plugins, signups,
};
use raidmgr_domain::signup::SignupInput;
use raidmgr_domain::{
    Attendance, DomainError, GrantMode, LockoutSource, ProposalStatus, Region, Role, SignupStatus,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Una escritura pedida por un plugin. Se serializa tal cual en `proposal.payload_json`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "op", rename_all = "kebab-case")]
pub enum WriteOp {
    SyncGuildMember {
        region: String,
        name: String,
        surname: String,
        blizzard_id: Option<i64>,
        class_id: Option<i64>,
        level: Option<i64>,
        rank_index: i64,
    },
    MarkLeftGuild {
        character_id: i64,
    },
    UpdateCharacterProfile {
        character_id: i64,
        blizzard_id: Option<i64>,
        name: Option<String>,
        surname: Option<String>,
        class_id: Option<i64>,
        level: Option<i64>,
    },
    RecordLockoutKill {
        character_id: i64,
        boss_id: i64,
        killed_at_ms: Option<i64>,
        source: String,
    },
    SetSignup {
        event_id: i64,
        character_id: i64,
        status: String,
        role: Option<String>,
        comment: Option<String>,
        on_behalf_of_user: i64,
    },
    SetAttendance {
        event_id: i64,
        character_id: i64,
        value: String,
    },
    NotifyUser {
        user_id: i64,
        kind: String,
        params_json: String,
        link: Option<String>,
    },
}

/// Resultado de una escritura (`write-outcome` del WIT).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    Applied,
    Proposed(i64),
    Denied(String),
}

impl WriteOp {
    /// Nombre de la operación (también es la `action` de la propuesta).
    pub fn name(&self) -> &'static str {
        match self {
            Self::SyncGuildMember { .. } => "sync-guild-member",
            Self::MarkLeftGuild { .. } => "mark-left-guild",
            Self::UpdateCharacterProfile { .. } => "update-character-profile",
            Self::RecordLockoutKill { .. } => "record-lockout-kill",
            Self::SetSignup { .. } => "set-signup",
            Self::SetAttendance { .. } => "set-attendance",
            Self::NotifyUser { .. } => "notify-user",
        }
    }

    /// Capacidad de escritura que exige.
    pub fn capability(&self) -> &'static str {
        match self {
            Self::SyncGuildMember { .. } | Self::MarkLeftGuild { .. } => "guild-sync",
            Self::UpdateCharacterProfile { .. } => "characters",
            Self::RecordLockoutKill { .. } => "lockouts",
            Self::SetSignup { .. } => "signups",
            Self::SetAttendance { .. } => "attendance",
            Self::NotifyUser { .. } => "notifications",
        }
    }

    /// Roster al que afecta (para las concesiones por roster y para quién decide la propuesta).
    pub async fn roster_scope(&self, pool: &sqlx::SqlitePool) -> DbResult<Option<i64>> {
        match self {
            Self::SetSignup { event_id, .. } | Self::SetAttendance { event_id, .. } => {
                Ok(events::get(pool, *event_id).await?.map(|e| e.roster_id))
            }
            _ => Ok(None),
        }
    }

    /// Aplica la escritura dentro de `tx`.
    pub async fn apply(&self, tx: &mut Tx<'_>) -> DbResult<()> {
        match self.clone() {
            Self::SyncGuildMember {
                region,
                name,
                surname,
                blizzard_id,
                class_id,
                level,
                rank_index,
            } => {
                let region: Region = region.parse()?;
                characters::sync_guild_member(
                    tx,
                    GuildMemberSync {
                        region,
                        name,
                        surname,
                        blizzard_id,
                        class_id,
                        level,
                        rank_index,
                    },
                )
                .await?;
            }
            Self::MarkLeftGuild { character_id } => {
                characters::mark_left_guild(tx, character_id).await?;
            }
            Self::UpdateCharacterProfile {
                character_id,
                blizzard_id,
                name,
                surname,
                class_id,
                level,
            } => {
                characters::update_profile(
                    tx,
                    ProfileUpdate {
                        character_id,
                        blizzard_id,
                        name,
                        surname,
                        class_id,
                        level,
                    },
                )
                .await?;
            }
            Self::RecordLockoutKill {
                character_id,
                boss_id,
                killed_at_ms,
                source,
            } => {
                let source: LockoutSource = source.parse()?;
                instances::record_kill(tx, character_id, boss_id, source, killed_at_ms).await?;
            }
            Self::SetSignup {
                event_id,
                character_id,
                status,
                role,
                comment,
                on_behalf_of_user,
            } => {
                let status: SignupStatus = status.parse()?;
                let role: Option<Role> = role.map(|r| r.parse()).transpose()?;
                signups::set(
                    tx,
                    on_behalf_of_user,
                    event_id,
                    character_id,
                    SignupInput {
                        status,
                        role,
                        comment,
                    },
                )
                .await?;
            }
            Self::SetAttendance {
                event_id,
                character_id,
                value,
            } => {
                let value: Attendance = value.parse()?;
                lineup::set_attendance(tx, event_id, character_id, value).await?;
            }
            Self::NotifyUser {
                user_id,
                kind,
                params_json,
                link,
            } => {
                let params: Value =
                    serde_json::from_str(&params_json).map_err(|_| DomainError::InvalidValue {
                        field: "params_json",
                        value: params_json,
                    })?;
                if link.as_deref().is_some_and(|l| !l.starts_with('/')) {
                    return Err(DomainError::InvalidValue {
                        field: "link",
                        value: link.unwrap_or_default(),
                    }
                    .into());
                }
                notifications::notify(tx, user_id, &kind, &params, link.as_deref()).await?;
            }
        }
        Ok(())
    }
}

/// Ejecuta una escritura de un plugin según su concesión. `tx` debe tener como actor al plugin.
pub async fn submit(
    tx: &mut Tx<'_>,
    pool: &sqlx::SqlitePool,
    plugin_id: &str,
    op: &WriteOp,
    reason: Option<&str>,
) -> DbResult<WriteOutcome> {
    let roster = op.roster_scope(pool).await?;
    let cap = format!("write:{}", op.capability());
    let mode = plugins::effective_mode(pool, plugin_id, &cap, roster).await?;
    match mode {
        Some(GrantMode::Direct) => {
            op.apply(tx).await?;
            Ok(WriteOutcome::Applied)
        }
        Some(GrantMode::Propose) if GrantMode::Propose.allowed_for(&cap) => {
            let payload = serde_json::to_value(op)?;
            let id = plugins::propose(tx, op.name(), &payload, reason, roster).await?;
            Ok(WriteOutcome::Proposed(id))
        }
        Some(GrantMode::Propose | GrantMode::Deny) | None => Ok(WriteOutcome::Denied(cap)),
    }
}

/// Acepta o rechaza una propuesta. Al aceptar, la escritura se aplica en la misma transacción
/// con la persona como actor. Si el dominio la rechaza (p. ej. el evento ya pasó), el error se
/// devuelve y la propuesta sigue pendiente: la persona puede rechazarla.
pub async fn decide_proposal(
    tx: &mut Tx<'_>,
    pool: &sqlx::SqlitePool,
    id: i64,
    approve: bool,
) -> DbResult<ProposalStatus> {
    let row = plugins::get_proposal(pool, id)
        .await?
        .ok_or(DomainError::NotFound)?;
    if !approve {
        plugins::decide(tx, id, ProposalStatus::Rejected, None).await?;
        return Ok(ProposalStatus::Rejected);
    }
    let op: WriteOp = serde_json::from_str(&row.payload_json)?;
    op.apply(tx).await?;
    plugins::decide(
        tx,
        id,
        ProposalStatus::Accepted,
        Some(&json!({ "applied": true, "plugin_id": row.plugin_id })),
    )
    .await?;
    Ok(ProposalStatus::Accepted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn payload_roundtrip() {
        let op = WriteOp::SetAttendance {
            event_id: 1,
            character_id: 2,
            value: "present".into(),
        };
        let v = serde_json::to_value(&op).unwrap_or_default();
        assert_eq!(v["op"], "set-attendance");
        let back: Result<WriteOp, _> = serde_json::from_value(v);
        assert_eq!(back.ok(), Some(op));
    }
}
