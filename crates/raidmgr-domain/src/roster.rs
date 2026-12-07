//! Rosters y pertenencias.
//!
//! Reglas (docs/02-dominio.md, invariantes 4-10):
//! - un personaje tiene como máximo una pertenencia activa por tamaño de roster;
//! - como máximo un RL activo por roster;
//! - al menos un rol posible por pertenencia;
//! - mínimos de tanks y heals coherentes con el tamaño;
//! - el tamaño de un roster con miembros no se cambia.

use crate::{DomainError, DomainResult, MgmtRole};

/// Longitud máxima del nombre de un roster.
pub const MAX_ROSTER_NAME: usize = 60;

/// Datos de un roster que se validan al crearlo o editarlo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RosterSpec {
    pub name: String,
    pub size: u32,
    pub min_tanks: u32,
    pub min_heals: u32,
}

impl RosterSpec {
    /// Valida el roster contra los tamaños permitidos de la configuración.
    pub fn validate(mut self, allowed_sizes: &[u32]) -> DomainResult<Self> {
        self.name = self.name.trim().to_owned();
        if self.name.is_empty() {
            return Err(DomainError::Required("name"));
        }
        if self.name.chars().count() > MAX_ROSTER_NAME {
            return Err(DomainError::TooLong {
                field: "name",
                max: MAX_ROSTER_NAME,
            });
        }
        if !allowed_sizes.contains(&self.size) {
            return Err(DomainError::SizeNotAllowed(self.size));
        }
        if self.min_tanks + self.min_heals > self.size {
            return Err(DomainError::MinimumsExceedSize);
        }
        Ok(self)
    }
}

/// Comprueba un cambio de tamaño: solo si el roster no tiene miembros activos.
pub fn check_size_change(old_size: u32, new_size: u32, active_members: u32) -> DomainResult<()> {
    if old_size != new_size && active_members > 0 {
        return Err(DomainError::RosterSizeLocked);
    }
    Ok(())
}

/// Una pertenencia activa del personaje (lo que hace falta para validar una nueva).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActiveMembership {
    pub roster_id: i64,
    pub roster_name: String,
    pub roster_size: u32,
}

/// ¿Puede el personaje entrar en el roster `target_id` de tamaño `target_size`?
///
/// Error legible si ya está en ese roster o en otro del mismo tamaño.
pub fn check_can_join(
    current: &[ActiveMembership],
    target_id: i64,
    target_size: u32,
) -> DomainResult<()> {
    if current.iter().any(|m| m.roster_id == target_id) {
        return Err(DomainError::AlreadyMember);
    }
    if let Some(m) = current.iter().find(|m| m.roster_size == target_size) {
        return Err(DomainError::AlreadyInRosterOfSize {
            roster_name: m.roster_name.clone(),
        });
    }
    Ok(())
}

/// ¿Se puede poner el cargo `role` a `character_id` si el RL actual es `current_leader`?
pub fn check_mgmt_role(
    role: MgmtRole,
    character_id: i64,
    current_leader: Option<i64>,
) -> DomainResult<()> {
    if role == MgmtRole::Leader && current_leader.is_some_and(|l| l != character_id) {
        return Err(DomainError::LeaderTaken);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    const SIZES: [u32; 3] = [10, 20, 40];

    fn spec(size: u32, t: u32, h: u32) -> RosterSpec {
        RosterSpec {
            name: " Núcleo ".into(),
            size,
            min_tanks: t,
            min_heals: h,
        }
    }

    #[test]
    fn spec_validation() {
        assert_eq!(
            spec(20, 2, 4).validate(&SIZES).map(|s| s.name),
            Ok("Núcleo".into())
        );
        assert_eq!(
            spec(25, 0, 0).validate(&SIZES),
            Err(DomainError::SizeNotAllowed(25))
        );
        assert_eq!(
            spec(10, 6, 5).validate(&SIZES),
            Err(DomainError::MinimumsExceedSize)
        );
        let empty = RosterSpec {
            name: "  ".into(),
            ..spec(10, 0, 0)
        };
        assert_eq!(empty.validate(&SIZES), Err(DomainError::Required("name")));
    }

    #[test]
    fn size_locked_with_members() {
        assert_eq!(
            check_size_change(20, 40, 3),
            Err(DomainError::RosterSizeLocked)
        );
        assert_eq!(check_size_change(20, 40, 0), Ok(()));
        assert_eq!(check_size_change(20, 20, 3), Ok(()));
    }

    #[test]
    fn one_roster_per_size() {
        let current = vec![ActiveMembership {
            roster_id: 1,
            roster_name: "A".into(),
            roster_size: 20,
        }];
        assert_eq!(
            check_can_join(&current, 2, 20),
            Err(DomainError::AlreadyInRosterOfSize {
                roster_name: "A".into()
            })
        );
        assert_eq!(check_can_join(&current, 3, 40), Ok(()));
        assert_eq!(check_can_join(&current, 4, 10), Ok(()));
        assert_eq!(
            check_can_join(&current, 1, 20),
            Err(DomainError::AlreadyMember)
        );
    }

    #[test]
    fn one_leader_per_roster() {
        assert_eq!(
            check_mgmt_role(MgmtRole::Leader, 5, Some(4)),
            Err(DomainError::LeaderTaken)
        );
        assert_eq!(check_mgmt_role(MgmtRole::Leader, 5, Some(5)), Ok(()));
        assert_eq!(check_mgmt_role(MgmtRole::Leader, 5, None), Ok(()));
        assert_eq!(check_mgmt_role(MgmtRole::Officer, 5, Some(4)), Ok(()));
    }

    proptest! {
        /// Aplicando solo altas que pasan la validación, nunca hay dos pertenencias del mismo tamaño.
        #[test]
        fn joins_never_duplicate_sizes(ops in proptest::collection::vec(0i64..9, 0..40)) {
            let mut current: Vec<ActiveMembership> = Vec::new();
            for roster_id in ops {
                // Un roster tiene siempre el mismo tamaño: se deriva del id.
                let size = SIZES[(roster_id as usize) % 3];
                if check_can_join(&current, roster_id, size).is_ok() {
                    current.push(ActiveMembership { roster_id, roster_name: roster_id.to_string(), roster_size: size });
                }
            }
            for s in SIZES {
                prop_assert!(current.iter().filter(|m| m.roster_size == s).count() <= 1);
            }
        }
    }
}
