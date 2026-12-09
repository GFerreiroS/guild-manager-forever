//! Módulo único de permisos (invariantes 13-16 y matriz de docs/02-dominio.md).
//!
//! Todo se decide aquí. La web solo oculta botones; quien impide es el servidor llamando a
//! [`Principal::can`] en cada petición. Tener permiso no permite saltarse las reglas del dominio.
//!
//! Los permisos se reparten por **áreas** con dos niveles, ver y editar (D-93). El GM los
//! configura por rango de la guild y para los cargos de roster (RL y oficial, que solo valen en
//! su roster). Lo que no se ha tocado sigue los valores por defecto de [`AreaSet::default_for`],
//! que son los de siempre. El GM y el desarrollador lo pueden todo y no se configuran.

use std::collections::HashMap;

use crate::{GuildRole, MgmtRole};

/// Una parte de la web que se puede abrir o cerrar a cada rango o cargo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Area {
    /// Apuntarse a los raids.
    Signup,
    /// Pestaña Guild (ver); alta manual de pjs, salidas y reclamos (editar).
    Guild,
    /// Aprobar cuentas nuevas.
    Users,
    /// Crear y archivar rosters, nombrar RL.
    Rosters,
    /// Oficiales del roster, mínimos, nombre y plugins del roster.
    RosterSettings,
    /// Añadir y quitar miembros y sus roles posibles.
    Members,
    /// Horario y eventos.
    Schedule,
    /// Convocatoria y préstamos.
    Lineup,
    /// Ver y marcar asistencia.
    Attendance,
    /// Lockouts manuales.
    Lockouts,
    /// Registro de auditoría.
    Audit,
    /// Usar "ver como".
    ViewAs,
}

impl Area {
    pub const ALL: [Area; 12] = [
        Area::Signup,
        Area::Guild,
        Area::Users,
        Area::Rosters,
        Area::RosterSettings,
        Area::Members,
        Area::Schedule,
        Area::Lineup,
        Area::Attendance,
        Area::Lockouts,
        Area::Audit,
        Area::ViewAs,
    ];

    /// Las que tienen sentido para un cargo de roster (solo valen en su roster).
    pub const ROSTER: [Area; 6] = [
        Area::RosterSettings,
        Area::Members,
        Area::Schedule,
        Area::Lineup,
        Area::Attendance,
        Area::Audit,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Area::Signup => "signup",
            Area::Guild => "guild",
            Area::Users => "users",
            Area::Rosters => "rosters",
            Area::RosterSettings => "roster-settings",
            Area::Members => "members",
            Area::Schedule => "schedule",
            Area::Lineup => "lineup",
            Area::Attendance => "attendance",
            Area::Lockouts => "lockouts",
            Area::Audit => "audit",
            Area::ViewAs => "view-as",
        }
    }

    pub fn parse(s: &str) -> Option<Area> {
        Area::ALL.into_iter().find(|a| a.as_str() == s)
    }

    /// ¿Tiene interruptor de "ver"?
    pub fn has_view(self) -> bool {
        matches!(
            self,
            Area::Guild | Area::Attendance | Area::Audit | Area::ViewAs
        )
    }

    /// ¿Tiene interruptor de "editar"?
    pub fn has_edit(self) -> bool {
        !matches!(self, Area::Audit | Area::ViewAs)
    }

    fn bit(self) -> u32 {
        1 << (self as u32)
    }
}

/// Ver y editar de un área.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Access {
    pub view: bool,
    pub edit: bool,
}

impl Access {
    /// Ver y usar (valor por defecto de un plugin).
    pub const ALL: Access = Access {
        view: true,
        edit: true,
    };

    /// Para un plugin: usar implica ver.
    #[must_use]
    pub fn normalize_plugin(self) -> Access {
        Access {
            view: self.view || self.edit,
            edit: self.edit,
        }
    }

    #[must_use]
    pub fn union(self, other: Access) -> Access {
        Access {
            view: self.view || other.view,
            edit: self.edit || other.edit,
        }
    }

    /// Ajusta a lo que el área admite: editar implica ver, y sin interruptor no hay permiso.
    #[must_use]
    pub fn normalize(self, area: Area) -> Access {
        let edit = self.edit && area.has_edit();
        let view = area.has_view() && (self.view || edit);
        Access { view, edit }
    }
}

/// Qué áreas puede ver y editar un rango o un cargo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AreaSet {
    view: u32,
    edit: u32,
}

impl AreaSet {
    pub fn get(&self, area: Area) -> Access {
        Access {
            view: self.view & area.bit() != 0,
            edit: self.edit & area.bit() != 0,
        }
    }

    pub fn set(&mut self, area: Area, access: Access) {
        let a = access.normalize(area);
        let b = area.bit();
        self.view = if a.view {
            self.view | b
        } else {
            self.view & !b
        };
        self.edit = if a.edit {
            self.edit | b
        } else {
            self.edit & !b
        };
    }

    fn with(mut self, areas: &[(Area, bool, bool)]) -> Self {
        for &(area, view, edit) in areas {
            self.set(area, Access { view, edit });
        }
        self
    }

    /// Unión (un usuario con varios pjs suma los permisos de sus rangos).
    #[must_use]
    pub fn union(self, other: AreaSet) -> AreaSet {
        AreaSet {
            view: self.view | other.view,
            edit: self.edit | other.edit,
        }
    }

    /// ¿Todo lo de `self` está en `other`?
    pub fn within(self, other: AreaSet) -> bool {
        self.view & !other.view == 0 && self.edit & !other.edit == 0
    }

    /// Valores por defecto (los de antes de D-93).
    pub fn default_for(subject: Subject) -> AreaSet {
        const E: bool = true;
        const V: bool = true;
        const N: bool = false;
        let base = AreaSet::default();
        match subject {
            Subject::Rank(GuildRole::Member) => base.with(&[
                (Area::Signup, N, E),
                (Area::Guild, V, N),
                (Area::Attendance, V, N),
            ]),
            Subject::Rank(GuildRole::Officer) => {
                let mut all = base;
                for a in Area::ALL {
                    all.set(a, Access { view: V, edit: E });
                }
                all
            }
            Subject::Rank(GuildRole::Gm) => AreaSet {
                view: u32::MAX,
                edit: u32::MAX,
            },
            Subject::RosterLeader => base.with(&[
                (Area::RosterSettings, N, E),
                (Area::Members, N, E),
                (Area::Schedule, N, E),
                (Area::Lineup, N, E),
                (Area::Attendance, V, E),
                (Area::Audit, V, N),
            ]),
            Subject::RosterOfficer => base.with(&[
                (Area::Members, N, E),
                (Area::Lineup, N, E),
                (Area::Attendance, V, E),
            ]),
        }
    }

    /// Los valores por defecto de `subject` con los cambios guardados por el GM.
    pub fn resolve(subject: Subject, overrides: &[(Area, Access)]) -> AreaSet {
        let mut set = AreaSet::default_for(subject);
        if matches!(subject, Subject::Rank(GuildRole::Gm)) {
            return set;
        }
        let allowed: &[Area] = if subject.is_roster() {
            &Area::ROSTER
        } else {
            &Area::ALL
        };
        for &(area, access) in overrides {
            if allowed.contains(&area) {
                set.set(area, access);
            }
        }
        set
    }
}

/// A quién se le configuran los permisos. Un rango vale según el rol de la web al que está
/// mapeado (que da sus valores por defecto); RL y oficial de roster solo valen en su roster.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Subject {
    Rank(GuildRole),
    RosterLeader,
    RosterOfficer,
}

impl Subject {
    pub fn is_roster(self) -> bool {
        matches!(self, Subject::RosterLeader | Subject::RosterOfficer)
    }
}

/// Permisos ya resueltos de un usuario.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Grants {
    /// Unión de los rangos de sus pjs.
    pub global: AreaSet,
    /// Lo que da ser RL de un roster (en ese roster).
    pub leader: AreaSet,
    /// Lo que da ser oficial de un roster (en ese roster).
    pub officer: AreaSet,
}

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
    /// Permisos configurados. Sin ellos, los de por defecto según `guild_role`.
    pub grants: Option<Grants>,
    /// Qué puede hacer con cada plugin (D-94). Un plugin que no está, todo (ver y usar).
    pub plugins: HashMap<String, Access>,
}

/// Acciones protegidas. Las que dependen de un roster llevan su id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Reclamar sus personajes.
    ClaimCharacter,
    /// Apuntarse con su pj u ofrecerse como voluntario.
    SignUp,
    /// Ver la pestaña Guild.
    ViewGuild,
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
    /// Horario y eventos del roster. Por rango, solo si el roster no tiene RL.
    ManageSchedule { roster_id: i64, has_leader: bool },
    /// Montar y publicar la convocatoria, préstamos.
    ManageLineup(i64),
    /// Ver la asistencia de un roster.
    ViewAttendance(i64),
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
    /// Activar y configurar un plugin en su roster.
    ConfigureRosterPlugin(i64),
    /// Conceder permisos a plugins y configuración global.
    ManagePlugins,
    /// Instalar plugins desde el marketplace (futuro).
    InstallPlugins,
    /// Zona horaria, idioma por defecto, rangos, permisos, instancias.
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

/// Qué pide una acción: un área, ver o editar, y el roster si va por roster.
enum Need {
    Always,
    GmOnly,
    Area {
        area: Area,
        edit: bool,
        roster: Option<i64>,
        /// Por rango solo vale si el roster no tiene RL (horario).
        global_only_without_leader: bool,
    },
}

fn need(action: Action) -> Need {
    let area = |area, edit, roster| Need::Area {
        area,
        edit,
        roster,
        global_only_without_leader: false,
    };
    match action {
        Action::ClaimCharacter | Action::ManageOwnData => Need::Always,
        Action::ManagePlugins
        | Action::InstallPlugins
        | Action::GuildSettings
        | Action::ViewDevelopers => Need::GmOnly,
        Action::SignUp => area(Area::Signup, true, None),
        Action::ViewGuild => area(Area::Guild, false, None),
        Action::ApproveClaims | Action::ManageCharacters => area(Area::Guild, true, None),
        Action::ApproveUsers => area(Area::Users, true, None),
        Action::ManageRosters | Action::AssignLeader(_) => area(Area::Rosters, true, None),
        Action::AssignOfficer(r) | Action::SetMinimums(r) | Action::ConfigureRosterPlugin(r) => {
            area(Area::RosterSettings, true, Some(r))
        }
        Action::ManageMembers(r) => area(Area::Members, true, Some(r)),
        Action::ManageSchedule {
            roster_id,
            has_leader,
        } => Need::Area {
            area: Area::Schedule,
            edit: true,
            roster: Some(roster_id),
            global_only_without_leader: has_leader,
        },
        Action::ManageLineup(r) => area(Area::Lineup, true, Some(r)),
        Action::ViewAttendance(r) => area(Area::Attendance, false, Some(r)),
        Action::MarkAttendance(r) => area(Area::Attendance, true, Some(r)),
        Action::RecordLockouts => area(Area::Lockouts, true, None),
        Action::ViewAuditAll => area(Area::Audit, false, None),
        Action::ViewAuditRoster(r) => area(Area::Audit, false, Some(r)),
        Action::ViewAs => area(Area::ViewAs, false, None),
    }
}

impl Principal {
    fn roster_role(&self, roster_id: i64) -> Option<MgmtRole> {
        self.roster_roles.get(&roster_id).copied()
    }

    fn is_gm(&self) -> bool {
        self.guild_role == Some(GuildRole::Gm)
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

    /// Los permisos configurados, o los de por defecto.
    pub fn grants(&self) -> Grants {
        self.grants.unwrap_or_else(|| Grants {
            global: self
                .guild_role
                .map_or_default(|r| AreaSet::default_for(Subject::Rank(r))),
            leader: AreaSet::default_for(Subject::RosterLeader),
            officer: AreaSet::default_for(Subject::RosterOfficer),
        })
    }

    /// Lo que da su cargo en un roster.
    fn roster_set(&self, g: &Grants, roster_id: i64) -> AreaSet {
        match self.roster_role(roster_id) {
            Some(MgmtRole::Leader) => g.leader,
            Some(MgmtRole::Officer) => g.officer,
            _ => AreaSet::default(),
        }
    }

    /// La comprobación central.
    pub fn can(&self, action: Action) -> bool {
        if self.is_developer || self.is_gm() {
            return true;
        }
        match need(action) {
            Need::Always => true,
            Need::GmOnly => false,
            Need::Area {
                area,
                edit,
                roster,
                global_only_without_leader,
            } => {
                let g = self.grants();
                let has = |set: AreaSet| {
                    let a = set.get(area);
                    if edit { a.edit } else { a.view || a.edit }
                };
                let global = has(g.global) && !global_only_without_leader;
                global || roster.is_some_and(|r| has(self.roster_set(&g, r)))
            }
        }
    }

    /// ¿Puede ver los paneles de un plugin (`use_` = false) o pulsar sus botones (`use_` = true)?
    pub fn can_plugin(&self, plugin_id: &str, use_: bool) -> bool {
        if self.is_developer || self.is_gm() {
            return true;
        }
        self.plugins
            .get(plugin_id)
            .is_none_or(|a| if use_ { a.edit } else { a.view || a.edit })
    }

    /// ¿Puede ver como `target`? Solo hacia quien no tenga nada que él no tenga, ni en
    /// general ni en ninguno de sus rosters; el desarrollador, a cualquiera.
    pub fn can_view_as(&self, target: &Principal) -> bool {
        if !self.can(Action::ViewAs) || self.user_id == target.user_id {
            return false;
        }
        if self.is_developer {
            return true;
        }
        if target.is_developer || (target.is_gm() && !self.is_gm()) {
            return false;
        }
        if self.is_gm() {
            return true;
        }
        let (mine, theirs) = (self.grants(), target.grants());
        if !theirs.global.within(mine.global) {
            return false;
        }
        // Lo que el otro puede hacer con un plugin y él no.
        let plugin_ids = self.plugins.keys().chain(target.plugins.keys());
        for id in plugin_ids {
            for use_ in [false, true] {
                if target.can_plugin(id, use_) && !self.can_plugin(id, use_) {
                    return false;
                }
            }
        }
        target.roster_roles.keys().all(|&r| {
            let t = theirs.global.union(target.roster_set(&theirs, r));
            let m = mine.global.union(self.roster_set(&mine, r));
            t.within(m)
        })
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
    fn view_guild_and_attendance() {
        row(Action::ViewGuild, [Y, Y, Y, Y, Y, Y]);
        row(Action::ViewAttendance(R), [Y, Y, Y, Y, Y, Y]);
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

    fn with_grants(p: Principal, g: Grants) -> Principal {
        Principal {
            grants: Some(g),
            ..p
        }
    }

    #[test]
    fn a_rank_can_be_given_or_taken_anything() {
        let mut g = member().grants();
        g.global.set(
            Area::Lineup,
            Access {
                view: false,
                edit: true,
            },
        );
        g.global.set(Area::Signup, Access::default());
        let p = with_grants(member(), g);
        assert!(
            p.can(Action::ManageLineup(OTHER)),
            "por rango vale en todos"
        );
        assert!(!p.can(Action::SignUp));
        assert!(!p.can(Action::ApproveUsers));
    }

    #[test]
    fn roster_roles_can_be_restricted() {
        let mut g = leader().grants();
        g.leader.set(Area::Lineup, Access::default());
        let p = with_grants(leader(), g);
        assert!(!p.can(Action::ManageLineup(R)));
        assert!(p.can(Action::ManageMembers(R)));
    }

    #[test]
    fn gm_and_developer_cannot_be_restricted() {
        let empty = Grants::default();
        assert!(with_grants(gm(), empty).can(Action::ApproveUsers));
        assert!(with_grants(dev(), empty).can(Action::GuildSettings));
        assert_eq!(
            AreaSet::resolve(
                Subject::Rank(GuildRole::Gm),
                &[(Area::Users, Access::default())]
            ),
            AreaSet::default_for(Subject::Rank(GuildRole::Gm))
        );
    }

    #[test]
    fn plugins_and_settings_stay_with_the_gm() {
        let mut g = guild_officer().grants();
        for a in Area::ALL {
            g.global.set(
                a,
                Access {
                    view: true,
                    edit: true,
                },
            );
        }
        let p = with_grants(guild_officer(), g);
        assert!(!p.can(Action::GuildSettings));
        assert!(!p.can(Action::ManagePlugins));
    }

    #[test]
    fn edit_implies_view_and_areas_without_switch_stay_off() {
        let mut s = AreaSet::default();
        s.set(
            Area::Attendance,
            Access {
                view: false,
                edit: true,
            },
        );
        assert_eq!(
            s.get(Area::Attendance),
            Access {
                view: true,
                edit: true
            }
        );
        s.set(
            Area::Audit,
            Access {
                view: true,
                edit: true,
            },
        );
        assert_eq!(
            s.get(Area::Audit),
            Access {
                view: true,
                edit: false
            }
        );
        s.set(
            Area::Signup,
            Access {
                view: true,
                edit: false,
            },
        );
        assert_eq!(s.get(Area::Signup), Access::default());
    }

    #[test]
    fn roster_subjects_ignore_global_areas() {
        let s = AreaSet::resolve(
            Subject::RosterLeader,
            &[(
                Area::Users,
                Access {
                    view: true,
                    edit: true,
                },
            )],
        );
        assert_eq!(s.get(Area::Users), Access::default());
    }

    #[test]
    fn view_as_compares_what_each_one_can_do() {
        let mut g = member().grants();
        g.global.set(
            Area::ViewAs,
            Access {
                view: true,
                edit: false,
            },
        );
        let viewer = Principal {
            user_id: 5,
            ..with_grants(member(), g)
        };
        assert!(viewer.can_view_as(&member()));
        assert!(
            !viewer.can_view_as(&leader()),
            "el RL puede más en su roster"
        );
        assert!(!viewer.can_view_as(&guild_officer()));
    }

    #[test]
    fn area_names_round_trip() {
        for a in Area::ALL {
            assert_eq!(Area::parse(a.as_str()), Some(a));
        }
        assert_eq!(Area::parse("nope"), None);
    }

    #[test]
    fn plugins_can_be_hidden_or_view_only() {
        let mut p = member();
        assert!(p.can_plugin("a/b", true), "por defecto se ve y se usa");
        p.plugins.insert(
            "a/b".into(),
            Access {
                view: true,
                edit: false,
            },
        );
        p.plugins.insert("c/d".into(), Access::default());
        assert!(p.can_plugin("a/b", false));
        assert!(!p.can_plugin("a/b", true));
        assert!(!p.can_plugin("c/d", false));
        assert!(p.can_plugin("e/f", true));
        let gm = Principal {
            plugins: p.plugins.clone(),
            ..gm()
        };
        assert!(gm.can_plugin("c/d", true), "el GM siempre");
    }

    #[test]
    fn view_as_respects_plugins() {
        let mut g = member().grants();
        g.global.set(
            Area::ViewAs,
            Access {
                view: true,
                edit: false,
            },
        );
        let mut viewer = Principal {
            user_id: 5,
            ..with_grants(member(), g)
        };
        viewer.plugins.insert("a/b".into(), Access::default());
        assert!(
            !viewer.can_view_as(&member()),
            "el otro usa un plugin que él no"
        );
        viewer.plugins.clear();
        assert!(viewer.can_view_as(&member()));
    }
}
