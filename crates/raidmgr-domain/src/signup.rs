//! Sign-ups (invariantes 3, 11 y 12).

use crate::{
    DomainError, DomainResult, MAX_SIGNUP_COMMENT, Role, RoleSet, SignupKind, SignupStatus,
};

/// Lo que envía el usuario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignupInput {
    pub status: SignupStatus,
    pub role: Option<Role>,
    pub comment: Option<String>,
}

/// Contexto que se lee de la base de datos para validar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignupContext {
    /// El pj está reclamado (aprobado) por el usuario que se apunta.
    pub claimed: bool,
    pub in_guild: bool,
    pub event_open: bool,
    /// Roles posibles si el pj es miembro activo del roster; `None` si no lo es (voluntario).
    pub member_roles: Option<RoleSet>,
    /// Para voluntarios: el pj tiene lockout de la instancia del evento.
    pub has_lockout: bool,
}

/// Sign-up validado y normalizado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidSignup {
    pub kind: SignupKind,
    pub status: SignupStatus,
    pub role: Option<Role>,
    pub comment: Option<String>,
}

/// Normaliza un comentario: vacío = ninguno; máximo 500 caracteres.
pub fn normalize_comment(comment: Option<&str>) -> DomainResult<Option<String>> {
    let Some(c) = comment.map(str::trim).filter(|c| !c.is_empty()) else {
        return Ok(None);
    };
    if c.chars().count() > MAX_SIGNUP_COMMENT {
        return Err(DomainError::TooLong {
            field: "comment",
            max: MAX_SIGNUP_COMMENT,
        });
    }
    Ok(Some(c.to_owned()))
}

/// Valida un sign-up. El tipo (miembro o voluntario) se deduce de la pertenencia.
pub fn validate(input: &SignupInput, ctx: SignupContext) -> DomainResult<ValidSignup> {
    if !ctx.claimed {
        return Err(DomainError::CharacterNotClaimed);
    }
    if !ctx.in_guild {
        return Err(DomainError::CharacterLeftGuild);
    }
    if !ctx.event_open {
        return Err(DomainError::EventClosed);
    }
    let kind = if ctx.member_roles.is_some() {
        SignupKind::Member
    } else {
        SignupKind::Volunteer
    };
    if kind == SignupKind::Volunteer {
        if input.status == SignupStatus::No {
            return Err(DomainError::VolunteerCannotDecline);
        }
        if ctx.has_lockout {
            return Err(DomainError::HasLockout);
        }
    }
    let role = if input.status == SignupStatus::No {
        None
    } else {
        let role = input.role.ok_or(DomainError::RoleRequired)?;
        if let Some(roles) = ctx.member_roles
            && !roles.contains(role)
        {
            return Err(DomainError::RoleNotAllowed);
        }
        Some(role)
    };
    Ok(ValidSignup {
        kind,
        status: input.status,
        role,
        comment: normalize_comment(input.comment.as_deref())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx() -> SignupContext {
        SignupContext {
            claimed: true,
            in_guild: true,
            event_open: true,
            member_roles: Some(RoleSet {
                tank: false,
                heal: true,
                dps: true,
            }),
            has_lockout: false,
        }
    }

    fn input(status: SignupStatus, role: Option<Role>) -> SignupInput {
        SignupInput {
            status,
            role,
            comment: None,
        }
    }

    #[test]
    fn member_signup_ok() {
        let s = validate(&input(SignupStatus::Yes, Some(Role::Heal)), ctx());
        assert_eq!(
            s.map(|s| (s.kind, s.role)),
            Ok((SignupKind::Member, Some(Role::Heal)))
        );
    }

    #[test]
    fn only_claimed_characters_sign_up() {
        let c = SignupContext {
            claimed: false,
            ..ctx()
        };
        assert_eq!(
            validate(&input(SignupStatus::Yes, Some(Role::Dps)), c),
            Err(DomainError::CharacterNotClaimed)
        );
    }

    #[test]
    fn role_required_except_no() {
        assert_eq!(
            validate(&input(SignupStatus::Late, None), ctx()),
            Err(DomainError::RoleRequired)
        );
        let s = validate(&input(SignupStatus::No, Some(Role::Dps)), ctx());
        assert_eq!(s.map(|s| s.role), Ok(None));
    }

    #[test]
    fn role_must_be_possible_in_roster() {
        assert_eq!(
            validate(&input(SignupStatus::Yes, Some(Role::Tank)), ctx()),
            Err(DomainError::RoleNotAllowed)
        );
    }

    #[test]
    fn volunteers() {
        let c = SignupContext {
            member_roles: None,
            ..ctx()
        };
        assert_eq!(
            validate(&input(SignupStatus::No, None), c),
            Err(DomainError::VolunteerCannotDecline)
        );
        let s = validate(&input(SignupStatus::Bench, Some(Role::Tank)), c);
        assert_eq!(s.map(|s| s.kind), Ok(SignupKind::Volunteer));
        let locked = SignupContext {
            has_lockout: true,
            ..c
        };
        assert_eq!(
            validate(&input(SignupStatus::Yes, Some(Role::Dps)), locked),
            Err(DomainError::HasLockout)
        );
    }

    #[test]
    fn closed_events_and_left_guild() {
        let c = SignupContext {
            event_open: false,
            ..ctx()
        };
        assert_eq!(
            validate(&input(SignupStatus::Yes, Some(Role::Dps)), c),
            Err(DomainError::EventClosed)
        );
        let c = SignupContext {
            in_guild: false,
            ..ctx()
        };
        assert_eq!(
            validate(&input(SignupStatus::Yes, Some(Role::Dps)), c),
            Err(DomainError::CharacterLeftGuild)
        );
    }

    #[test]
    fn comments() {
        assert_eq!(normalize_comment(Some("   ")), Ok(None));
        assert_eq!(normalize_comment(Some(" hola ")), Ok(Some("hola".into())));
        assert!(normalize_comment(Some(&"x".repeat(501))).is_err());
        assert!(normalize_comment(Some(&"ñ".repeat(500))).is_ok());
    }
}
