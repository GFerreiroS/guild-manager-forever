//! Enumeraciones del dominio con su representación textual en la base de datos.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::DomainError;

macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(rename_all = "snake_case")]
        pub enum $name { $($variant),+ }

        impl $name {
            /// Todas las variantes, en orden.
            pub const ALL: &'static [$name] = &[$($name::$variant),+];

            /// Texto con el que se guarda en la base de datos.
            pub const fn as_str(self) -> &'static str {
                match self { $($name::$variant => $text),+ }
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl FromStr for $name {
            type Err = DomainError;
            fn from_str(s: &str) -> Result<Self, Self::Err> {
                match s {
                    $($text => Ok($name::$variant),)+
                    other => Err(DomainError::InvalidValue {
                        field: stringify!($name),
                        value: other.to_owned(),
                    }),
                }
            }
        }
    };
}

text_enum!(
    /// Región de Battle.net. Forever no tiene reinos: los nombres son únicos por región.
    Region { Eu => "eu", Us => "us", Kr => "kr", Tw => "tw" }
);

text_enum!(
    /// Rol en una raid.
    Role { Tank => "tank", Heal => "heal", Dps => "dps" }
);

text_enum!(
    /// Cargo de un personaje dentro de una pertenencia.
    MgmtRole { Leader => "leader", Officer => "officer", Member => "member" }
);

text_enum!(
    /// Respuesta a un evento.
    SignupStatus { Yes => "yes", No => "no", Late => "late", Tentative => "tentative", Bench => "bench" }
);

text_enum!(
    /// Tipo de sign-up: miembro del roster o voluntario de fuera.
    SignupKind { Member => "member", Volunteer => "volunteer" }
);

text_enum!(
    /// Origen de una plaza de la convocatoria.
    LineupSource { Member => "member", Loan => "loan" }
);

text_enum!(
    /// Estado de un préstamo.
    LoanStatus { Pending => "pending", Accepted => "accepted", Declined => "declined" }
);

text_enum!(
    /// Asistencia marcada después de la raid.
    Attendance { Present => "present", Late => "late", NoShow => "no_show", Excused => "excused" }
);

text_enum!(
    /// Estado de un evento.
    EventStatus { Scheduled => "scheduled", Cancelled => "cancelled", Done => "done" }
);

text_enum!(
    /// Fuente de un lockout.
    LockoutSource { Wcl => "wcl", Addon => "addon", Blizzard => "blizzard", Manual => "manual" }
);

text_enum!(
    /// Rol de la aplicación que sale del rango en la guild.
    GuildRole { Member => "member", Officer => "officer", Gm => "gm" }
);

text_enum!(
    /// Estado del reclamo de un personaje.
    ClaimStatus { Unclaimed => "unclaimed", Pending => "pending", Approved => "approved" }
);

text_enum!(
    /// Estado de una cuenta: el registro queda pendiente hasta que un oficial lo aprueba.
    AccountStatus { Pending => "pending", Active => "active", Rejected => "rejected" }
);

text_enum!(
    /// Cómo se reclamó un personaje.
    ClaimMethod { Bnet => "bnet", Officer => "officer" }
);

text_enum!(
    /// Modo de una concesión a un plugin.
    GrantMode { Direct => "direct", Propose => "propose", Deny => "deny" }
);

/// Escrituras de plugin que solo admiten "directo" o "nada", nunca "proponer" (D-85): las
/// sincronizaciones masivas (una propuesta por pj llenaría la bandeja y aceptarlas tarde
/// aplicaría datos viejos) y la identidad (un login no puede esperar a que alguien lo acepte).
pub const DIRECT_ONLY_WRITES: [&str; 3] = ["guild-sync", "characters", "identity"];

impl GrantMode {
    /// ¿Se puede conceder este modo a esta capacidad (`write:x` o `x`)?
    pub fn allowed_for(self, capability: &str) -> bool {
        let cap = capability.strip_prefix("write:").unwrap_or(capability);
        self != Self::Propose || !DIRECT_ONLY_WRITES.contains(&cap)
    }

    /// Modo con el que se instala un plugin nuevo para una escritura: "proponer", o "nada" si
    /// la capacidad no admite proponer (el GM la activa a mano).
    pub fn default_for_write(capability: &str) -> Self {
        if Self::Propose.allowed_for(capability) {
            Self::Propose
        } else {
            Self::Deny
        }
    }

    /// Modos que se ofrecen para una capacidad.
    pub fn options_for(capability: &str) -> Vec<Self> {
        Self::ALL
            .iter()
            .copied()
            .filter(|m| m.allowed_for(capability))
            .collect()
    }
}

text_enum!(
    /// Estado de una propuesta de plugin.
    ProposalStatus { Pending => "pending", Accepted => "accepted", Rejected => "rejected", Expired => "expired", Failed => "failed" }
);

/// Roles posibles de un personaje en un roster. Al menos uno.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RoleSet {
    pub tank: bool,
    pub heal: bool,
    pub dps: bool,
}

impl RoleSet {
    /// Construye el conjunto comprobando que hay al menos un rol.
    pub fn new(tank: bool, heal: bool, dps: bool) -> Result<Self, DomainError> {
        let set = Self { tank, heal, dps };
        if set.is_empty() {
            return Err(DomainError::NoRoles);
        }
        Ok(set)
    }

    pub const fn is_empty(self) -> bool {
        !(self.tank || self.heal || self.dps)
    }

    pub const fn contains(self, role: Role) -> bool {
        match role {
            Role::Tank => self.tank,
            Role::Heal => self.heal,
            Role::Dps => self.dps,
        }
    }

    /// Roles en orden fijo (tank, heal, dps).
    pub fn roles(self) -> Vec<Role> {
        Role::ALL
            .iter()
            .copied()
            .filter(|r| self.contains(*r))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_roundtrip() {
        for r in Attendance::ALL {
            assert_eq!(r.as_str().parse::<Attendance>().ok(), Some(*r));
        }
        assert!("x".parse::<Role>().is_err());
    }

    #[test]
    fn syncs_and_identity_cannot_be_proposed() {
        for cap in [
            "guild-sync",
            "write:guild-sync",
            "write:characters",
            "write:identity",
        ] {
            assert!(!GrantMode::Propose.allowed_for(cap), "{cap}");
            assert!(GrantMode::Direct.allowed_for(cap));
            assert!(GrantMode::Deny.allowed_for(cap));
            assert_eq!(GrantMode::default_for_write(cap), GrantMode::Deny);
            assert_eq!(
                GrantMode::options_for(cap),
                vec![GrantMode::Direct, GrantMode::Deny]
            );
        }
        for cap in [
            "write:signups",
            "attendance",
            "write:lockouts",
            "notifications",
        ] {
            assert!(GrantMode::Propose.allowed_for(cap), "{cap}");
            assert_eq!(GrantMode::default_for_write(cap), GrantMode::Propose);
        }
    }

    #[test]
    fn roleset_needs_one_role() {
        assert_eq!(RoleSet::new(false, false, false), Err(DomainError::NoRoles));
        let s = RoleSet::new(true, false, true).unwrap_or_default();
        assert_eq!(s.roles(), vec![Role::Tank, Role::Dps]);
        assert!(!s.contains(Role::Heal));
    }
}
