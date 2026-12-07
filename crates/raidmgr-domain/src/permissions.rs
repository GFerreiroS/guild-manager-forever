//! Módulo único de permisos (invariantes 19-23 y matriz de docs/02-dominio.md).
//!
//! Todo se decide aquí. La web solo oculta botones; quien impide es el servidor llamando a
//! [`Principal::can`] en cada petición. Tener permiso no permite saltarse las reglas del dominio.

use std::collections::HashMap;

use crate::{GuildRole, MgmtRole};

/// Quién hace la petición, ya resuelto desde la base de datos y la configuración.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Principal {
    pub user_id: i64,
    /// Rol desarrollador (solo desde la configuración del servidor).
    pub is_developer: bool,
    /// Mejor rol de guild entre sus pjs reclamados que siguen en la guild.
    pub guild_role: Option<GuildRole>,
    /// Mejor cargo por roster (no archivado) entre sus pjs reclamados.
    pub roster_roles: HashMap<i64, MgmtRole>,
}

/// Acciones protegidas. Las que dependen de un roster llevan su id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Reclamar sus personajes.
    ClaimCharacter,
    /// Apuntarse con su pj u ofrecerse como voluntario.
    SignUp,
    /// Crear y archivar rosters.
    ManageRosters,
    /// Nombrar o cambiar el RL.
    AssignLeader(i64),
    /// Nombrar oficiales del roster.
    AssignOfficer(i64),
    /// Añadir y quitar miembros (y editar sus roles posibles).
    ManageMembers(i64),
    /// Configurar mínimos de tanks y heals (y el nombre del roster).
    SetMinimums(i64),
    /// Horario y eventos del roster. Los oficiales de guild, solo si el roster no tiene RL.
    ManageSchedule { roster_id: i64, has_leader: bool },
    /// Montar y publicar la convocatoria, préstamos.
    ManageLineup(i64),
    /// Marcar asistencia.
    MarkAttendance(i64),
    /// Aprobar reclamos manuales de pjs.
    ApproveClaims,
    /// Aprobar o rechazar cuentas nuevas.
    ApproveUsers,
    /// Alta manual de pjs, marcar salidas de la guild.
    ManageCharacters,
    /// Lockouts manuales.
    RecordLockouts,
    /// Decidir propuestas de plugins de un roster.
    DecideRosterProposal(i64),
    /// Decidir propuestas de plugins globales.
    DecideGlobalProposal,
    /// Activar y configurar un plugin en su roster.
    ConfigureRosterPlugin(i64),
    /// Conceder permisos a plugins y configuración global.
    ManagePlugins,
    /// Instalar plugins desde el marketplace (futuro).
    InstallPlugins,
    /// Zona horaria, idioma por defecto, mapeo de rangos, instancias.
    GuildSettings,
    /// Ver toda la auditoría.
    ViewAuditAll,
    /// Ver la auditoría de un roster.
    ViewAuditRoster(i64),
    /// Usar "ver como".
    ViewAs,
    /// Ver quién es desarrollador.
    ViewDevelopers,
    /// Exportar o borrar sus propios datos.
    ManageOwnData,
}

/// Nivel para comparar permisos en "ver como" (mayor = más permisos).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    None,
    Member,
    RosterOfficer,
    Leader,
    GuildOfficer,
    Gm,
    Developer,
}

impl Principal {
    fn roster_role(&self, roster_id: i64) -> Option<MgmtRole> {
        self.roster_roles.get(&roster_id).copied()
    }

    fn is_gm(&self) -> bool {
        self.guild_role == Some(GuildRole::Gm)
    }

    /// Oficial de guild o GM.
    fn is_guild_officer(&self) -> bool {
        matches!(self.guild_role, Some(GuildRole::Officer | GuildRole::Gm))
    }

    fn is_leader_of(&self, roster_id: i64) -> bool {
        self.roster_role(roster_id) == Some(MgmtRole::Leader)
    }

    /// RL u oficial del roster.
    fn is_staff_of(&self, roster_id: i64) -> bool {
        matches!(
            self.roster_role(roster_id),
            Some(MgmtRole::Leader | MgmtRole::Officer)
        )
    }

    /// ¿Lidera algún roster?
    pub fn leads_any(&self) -> bool {
        self.roster_roles.values().any(|r| *r == MgmtRole::Leader)
    }

    /// ¿Es RL u oficial de algún roster?
    pub fn staffs_any(&self) -> bool {
        self.roster_roles
            .values()
            .any(|r| matches!(r, MgmtRole::Leader | MgmtRole::Officer))
    }

    /// La comprobación central.
    pub fn can(&self, action: Action) -> bool {
        if self.is_developer {
            return true;
        }
        let officer = self.is_guild_officer();
        match action {
            Action::ClaimCharacter | Action::SignUp | Action::ManageOwnData => true,
            Action::ManageRosters
            | Action::AssignLeader(_)
            | Action::ApproveClaims
            | Action::ApproveUsers
            | Action::ManageCharacters
            | Action::RecordLockouts
            | Action::DecideGlobalProposal
            | Action::ViewAuditAll
            | Action::ViewAs => officer,
            Action::AssignOfficer(r)
            | Action::SetMinimums(r)
            | Action::ConfigureRosterPlugin(r)
            | Action::ViewAuditRoster(r) => officer || self.is_leader_of(r),
            Action::ManageMembers(r)
            | Action::ManageLineup(r)
            | Action::MarkAttendance(r)
            | Action::DecideRosterProposal(r) => officer || self.is_staff_of(r),
            Action::ManageSchedule {
                roster_id,
                has_leader,
            } => self.is_gm() || self.is_leader_of(roster_id) || (officer && !has_leader),
            Action::ManagePlugins
            | Action::InstallPlugins
            | Action::GuildSettings
            | Action::ViewDevelopers => self.is_gm(),
        }
    }

    /// Nivel de permisos (para "ver como").
    pub fn level(&self) -> Level {
        if self.is_developer {
            Level::Developer
        } else if self.is_gm() {
            Level::Gm
        } else if self.is_guild_officer() {
            Level::GuildOfficer
        } else if self.leads_any() {
            Level::Leader
        } else if self.staffs_any() {
            Level::RosterOfficer
        } else if self.guild_role.is_some() {
            Level::Member
        } else {
            Level::None
        }
    }

    /// ¿Puede ver como `target`? Solo hacia permisos iguales o menores; el desarrollador, a cualquiera.
    pub fn can_view_as(&self, target: &Principal) -> bool {
        if !self.can(Action::ViewAs) || self.user_id == target.user_id {
            return false;
        }
        self.is_developer || target.level() <= self.level()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R: i64 = 1;
    const OTHER: i64 = 2;

    fn member() -> Principal {
        Principal {
            user_id: 1,
            guild_role: Some(GuildRole::Member),
            ..Default::default()
        }
    }
    fn roster_officer() -> Principal {
        Principal {
            roster_roles: HashMap::from([(R, MgmtRole::Officer)]),
            ..member()
        }
    }
    fn leader() -> Principal {
        Principal {
            roster_roles: HashMap::from([(R, MgmtRole::Leader)]),
            ..member()
        }
    }
    fn guild_officer() -> Principal {
        Principal {
            guild_role: Some(GuildRole::Officer),
            ..member()
        }
    }
    fn gm() -> Principal {
        Principal {
            guild_role: Some(GuildRole::Gm),
            ..member()
        }
    }
    fn dev() -> Principal {
        Principal {
            user_id: 9,
            is_developer: true,
            guild_role: None,
            ..Default::default()
        }
    }

    /// Comprueba una fila de la matriz: [miembro, of. roster, RL, of. guild, GM, dev].
    fn row(action: Action, expected: [bool; 6]) {
        let who = [
            member(),
            roster_officer(),
            leader(),
            guild_officer(),
            gm(),
            dev(),
        ];
        let names = ["miembro", "of. roster", "RL", "of. guild", "GM", "dev"];
        for ((p, exp), name) in who.iter().zip(expected).zip(names) {
            assert_eq!(p.can(action), exp, "{action:?} para {name}");
        }
    }

    const Y: bool = true;
    const N: bool = false;

    #[test]
    fn claim_characters() {
        row(Action::ClaimCharacter, [Y, Y, Y, Y, Y, Y]);
    }
    #[test]
    fn sign_up() {
        row(Action::SignUp, [Y, Y, Y, Y, Y, Y]);
    }
    #[test]
    fn create_archive_rosters() {
        row(Action::ManageRosters, [N, N, N, Y, Y, Y]);
    }
    #[test]
    fn assign_leader() {
        row(Action::AssignLeader(R), [N, N, N, Y, Y, Y]);
    }
    #[test]
    fn assign_officers() {
        row(Action::AssignOfficer(R), [N, N, Y, Y, Y, Y]);
    }
    #[test]
    fn manage_members() {
        row(Action::ManageMembers(R), [N, Y, Y, Y, Y, Y]);
    }
    #[test]
    fn set_minimums() {
        row(Action::SetMinimums(R), [N, N, Y, Y, Y, Y]);
    }
    #[test]
    fn schedule_with_leader() {
        row(
            Action::ManageSchedule {
                roster_id: R,
                has_leader: true,
            },
            [N, N, Y, N, Y, Y],
        );
    }
    #[test]
    fn schedule_without_leader() {
        row(
            Action::ManageSchedule {
                roster_id: R,
                has_leader: false,
            },
            [N, N, Y, Y, Y, Y],
        );
    }
    #[test]
    fn lineup_and_loans() {
        row(Action::ManageLineup(R), [N, Y, Y, Y, Y, Y]);
    }
    #[test]
    fn attendance() {
        row(Action::MarkAttendance(R), [N, Y, Y, Y, Y, Y]);
    }
    #[test]
    fn approve_claims() {
        row(Action::ApproveClaims, [N, N, N, Y, Y, Y]);
    }
    #[test]
    fn approve_users() {
        row(Action::ApproveUsers, [N, N, N, Y, Y, Y]);
    }
    #[test]
    fn manual_characters() {
        row(Action::ManageCharacters, [N, N, N, Y, Y, Y]);
    }
    #[test]
    fn roster_proposals() {
        row(Action::DecideRosterProposal(R), [N, Y, Y, Y, Y, Y]);
    }
    #[test]
    fn global_proposals() {
        row(Action::DecideGlobalProposal, [N, N, N, Y, Y, Y]);
    }
    #[test]
    fn roster_plugins() {
        row(Action::ConfigureRosterPlugin(R), [N, N, Y, Y, Y, Y]);
    }
    #[test]
    fn plugin_grants() {
        row(Action::ManagePlugins, [N, N, N, N, Y, Y]);
    }
    #[test]
    fn install_plugins() {
        row(Action::InstallPlugins, [N, N, N, N, Y, Y]);
    }
    #[test]
    fn guild_settings() {
        row(Action::GuildSettings, [N, N, N, N, Y, Y]);
    }
    #[test]
    fn audit_roster() {
        row(Action::ViewAuditRoster(R), [N, N, Y, Y, Y, Y]);
    }
    #[test]
    fn audit_all() {
        row(Action::ViewAuditAll, [N, N, N, Y, Y, Y]);
    }
    #[test]
    fn view_as() {
        row(Action::ViewAs, [N, N, N, Y, Y, Y]);
    }
    #[test]
    fn view_developers() {
        row(Action::ViewDevelopers, [N, N, N, N, Y, Y]);
    }
    #[test]
    fn own_data() {
        row(Action::ManageOwnData, [Y, Y, Y, Y, Y, Y]);
    }

    #[test]
    fn roster_roles_do_not_leak_to_other_rosters() {
        for action in [
            Action::ManageMembers(OTHER),
            Action::ManageLineup(OTHER),
            Action::AssignOfficer(OTHER),
        ] {
            assert!(!leader().can(action), "{action:?}");
            assert!(!roster_officer().can(action), "{action:?}");
        }
    }

    #[test]
    fn view_as_only_equal_or_lower() {
        let officer = Principal {
            user_id: 2,
            ..guild_officer()
        };
        let gm = Principal { user_id: 3, ..gm() };
        assert!(officer.can_view_as(&leader()));
        assert!(!officer.can_view_as(&gm));
        assert!(gm.can_view_as(&officer));
        assert!(!gm.can_view_as(&dev()));
        assert!(dev().can_view_as(&gm));
        assert!(!leader().can_view_as(&member()), "un RL no usa ver como");
        assert!(!gm.can_view_as(&gm), "no a sí mismo");
    }

    #[test]
    fn levels() {
        assert_eq!(member().level(), Level::Member);
        assert_eq!(roster_officer().level(), Level::RosterOfficer);
        assert_eq!(leader().level(), Level::Leader);
        assert_eq!(Principal::default().level(), Level::None);
        assert!(Level::Developer > Level::Gm);
    }
}
