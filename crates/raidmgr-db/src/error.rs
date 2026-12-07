//! Errores de la capa de datos y traducción de restricciones de SQLite a errores de dominio.

use raidmgr_domain::DomainError;
use thiserror::Error;

pub type DbResult<T> = Result<T, DbError>;

#[derive(Debug, Error)]
pub enum DbError {
    #[error(transparent)]
    Domain(#[from] DomainError),
    #[error("base de datos: {0}")]
    Sqlx(sqlx::Error),
    #[error("migraciones: {0}")]
    Migrate(String),
    #[error("E/S: {0}")]
    Io(String),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl DbError {
    /// El error de dominio, si lo es.
    pub fn domain(&self) -> Option<&DomainError> {
        match self {
            Self::Domain(d) => Some(d),
            _ => None,
        }
    }
}

impl From<sqlx::Error> for DbError {
    fn from(e: sqlx::Error) -> Self {
        if matches!(e, sqlx::Error::RowNotFound) {
            return Self::Domain(DomainError::NotFound);
        }
        if let Some(db) = e.as_database_error()
            && let Some(d) = constraint_to_domain(db.message())
        {
            return Self::Domain(d);
        }
        Self::Sqlx(e)
    }
}

/// Traduce el mensaje de una restricción violada a un error legible.
///
/// Las validaciones de dominio se hacen antes en el código; esto es la red de seguridad
/// para cuando dos escrituras compiten o alguien se salta la capa de dominio.
pub fn constraint_to_domain(msg: &str) -> Option<DomainError> {
    let m = msg;
    if m.contains("UNIQUE constraint failed: roster_member.character_id, roster_member.roster_size")
    {
        return Some(DomainError::AlreadyInRosterOfSize {
            roster_name: String::new(),
        });
    }
    if m.contains("UNIQUE constraint failed: roster_member.roster_id, roster_member.character_id") {
        return Some(DomainError::AlreadyMember);
    }
    if m.contains("UNIQUE constraint failed: roster_member.roster_id") {
        return Some(DomainError::LeaderTaken);
    }
    if m.contains("UNIQUE constraint failed: roster.name") {
        return Some(DomainError::RosterNameTaken);
    }
    if m.contains("UNIQUE constraint failed: game_character.region, game_character.lookup_key") {
        return Some(DomainError::CharacterExists);
    }
    if m.contains("UNIQUE constraint failed: lineup_slot") {
        return Some(DomainError::AlreadyInLineup);
    }
    if m.contains("UNIQUE constraint failed") {
        return Some(DomainError::InvalidValue {
            field: "unique",
            value: m.to_owned(),
        });
    }
    // Referencia a algo que no existe (p. ej. una instancia borrada o un id inventado).
    if m.contains("FOREIGN KEY constraint failed") {
        return Some(DomainError::NotFound);
    }
    if m.contains("CHECK constraint failed") {
        return Some(DomainError::InvalidValue {
            field: "check",
            value: m.to_owned(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_constraints() {
        assert_eq!(
            constraint_to_domain("UNIQUE constraint failed: roster_member.roster_id"),
            Some(DomainError::LeaderTaken)
        );
        assert_eq!(
            constraint_to_domain("UNIQUE constraint failed: roster.name"),
            Some(DomainError::RosterNameTaken)
        );
        assert!(constraint_to_domain("disk I/O error").is_none());
    }
}
