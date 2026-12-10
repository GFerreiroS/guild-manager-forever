//! Errores del dominio. Cada variante tiene una clave de Fluent (`err-*`) para mostrarse
//! al usuario en su idioma.

use thiserror::Error;

pub type DomainResult<T> = Result<T, DomainError>;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum DomainError {
    #[error("valor no válido para {field}: {value}")]
    InvalidValue { field: &'static str, value: String },
    #[error("campo obligatorio: {0}")]
    Required(&'static str),
    #[error("texto demasiado largo: {field} (máx. {max})")]
    TooLong { field: &'static str, max: usize },
    #[error("no encontrado")]
    NotFound,
    #[error("permiso denegado")]
    Forbidden,
    #[error("modo ver como: solo lectura")]
    ReadOnlyViewAs,

    // Cuentas
    #[error("nombre de usuario no válido")]
    BadUsername,
    #[error("ese nombre de usuario ya existe")]
    UsernameTaken,
    #[error("la contraseña debe tener al menos {min} caracteres")]
    WeakPassword { min: usize },
    #[error("usuario o contraseña incorrectos")]
    InvalidCredentials,
    #[error("la cuenta está pendiente de aprobación")]
    AccountPending,
    #[error("la cuenta no está activa")]
    AccountInactive,
    #[error("esa cuenta externa ya está vinculada a otro usuario")]
    IdentityTaken,
    #[error("el login ha caducado; vuelve a intentarlo")]
    LoginExpired,
    #[error("el correo no es válido")]
    BadEmail,
    #[error("ese correo ya lo usa otra cuenta")]
    EmailTaken,
    #[error("el enlace para cambiar la contraseña ha caducado o ya se usó")]
    ResetLinkExpired,
    #[error("demasiados intentos; espera unos minutos")]
    TooManyAttempts,
    #[error("las contraseñas no coinciden")]
    PasswordMismatch,
    #[error("es tu única forma de entrar: crea antes una contraseña")]
    LastLoginMethod,

    // Personajes
    #[error("ya existe un personaje con ese nombre y apellido")]
    CharacterExists,
    #[error("el personaje no está reclamado")]
    CharacterNotClaimed,
    #[error("el personaje ya está reclamado")]
    CharacterAlreadyClaimed,
    #[error("el personaje no es tuyo")]
    NotYourCharacter,
    #[error("el personaje no está en la guild")]
    CharacterLeftGuild,

    // Rosters
    #[error("tamaño de roster no permitido: {0}")]
    SizeNotAllowed(u32),
    #[error("ya existe un roster con ese nombre")]
    RosterNameTaken,
    #[error("los mínimos superan el tamaño")]
    MinimumsExceedSize,
    #[error("el roster está archivado")]
    RosterArchived,
    #[error("el tamaño de un roster con miembros no se cambia")]
    RosterSizeLocked,
    #[error("el personaje ya está en el roster «{roster_name}» del mismo tamaño")]
    AlreadyInRosterOfSize { roster_name: String },
    #[error("el personaje ya es miembro de este roster")]
    AlreadyMember,
    #[error("el roster ya tiene RL")]
    LeaderTaken,
    #[error("hace falta al menos un rol posible")]
    NoRoles,
    #[error("el personaje no es miembro de este roster")]
    NotMember,

    // Eventos y sign-ups
    #[error("el evento está cancelado o terminado")]
    EventClosed,
    #[error("el rol es obligatorio salvo con «no»")]
    RoleRequired,
    #[error("ese rol no está entre los posibles del personaje en este roster")]
    RoleNotAllowed,
    #[error("un voluntario no puede responder «no»")]
    VolunteerCannotDecline,
    #[error("un miembro del roster no se apunta como voluntario")]
    MemberCannotVolunteer,
    #[error("zona horaria desconocida: {0}")]
    UnknownTimezone(String),
    #[error("fecha u hora no válida")]
    InvalidDateTime,

    // Convocatoria
    #[error("la convocatoria está completa ({size})")]
    LineupFull { size: u32 },
    #[error("el personaje ya está en la convocatoria")]
    AlreadyInLineup,
    #[error("el personaje no está en la convocatoria")]
    NotInLineup,
    #[error("el personaje tiene lockout de esta instancia")]
    HasLockout,
    #[error("el evento no tiene instancia: no se pueden validar préstamos")]
    LoanNeedsInstance,
    #[error("el préstamo ya está respondido")]
    LoanAlreadyAnswered,
    #[error("no es un préstamo")]
    NotALoan,
    #[error("la asistencia se marca cuando la raid ha empezado")]
    AttendanceTooEarly,

    // Plugins
    #[error("el plugin no está disponible")]
    PluginUnavailable,
    #[error("el plugin ha fallado")]
    PluginFailed,
    #[error("la URL del marketplace no es válida")]
    MarketplaceUrl,
    #[error("ese marketplace ya está añadido")]
    MarketplaceExists,
    #[error("no se pudo instalar el plugin")]
    PluginInstallFailed,
}

impl DomainError {
    /// Clave de Fluent con la que se muestra el error.
    pub const fn fluent_key(&self) -> &'static str {
        match self {
            Self::InvalidValue { .. } => "err-invalid-value",
            Self::Required(_) => "err-required",
            Self::TooLong { .. } => "err-too-long",
            Self::NotFound => "err-not-found",
            Self::Forbidden => "err-forbidden",
            Self::ReadOnlyViewAs => "err-view-as-read-only",
            Self::BadUsername => "err-bad-username",
            Self::UsernameTaken => "err-username-taken",
            Self::WeakPassword { .. } => "err-weak-password",
            Self::InvalidCredentials => "err-invalid-credentials",
            Self::AccountPending => "err-account-pending",
            Self::AccountInactive => "err-account-inactive",
            Self::IdentityTaken => "err-identity-taken",
            Self::LoginExpired => "err-login-expired",
            Self::BadEmail => "err-bad-email",
            Self::EmailTaken => "err-email-taken",
            Self::ResetLinkExpired => "err-reset-link-expired",
            Self::TooManyAttempts => "err-too-many-attempts",
            Self::PasswordMismatch => "err-password-mismatch",
            Self::LastLoginMethod => "err-last-login-method",
            Self::CharacterExists => "err-character-exists",
            Self::CharacterNotClaimed => "err-character-not-claimed",
            Self::CharacterAlreadyClaimed => "err-character-already-claimed",
            Self::NotYourCharacter => "err-not-your-character",
            Self::CharacterLeftGuild => "err-character-left-guild",
            Self::SizeNotAllowed(_) => "err-size-not-allowed",
            Self::RosterNameTaken => "err-roster-name-taken",
            Self::MinimumsExceedSize => "err-minimums-exceed-size",
            Self::RosterArchived => "err-roster-archived",
            Self::RosterSizeLocked => "err-roster-size-locked",
            Self::AlreadyInRosterOfSize { .. } => "err-already-in-roster-of-size",
            Self::AlreadyMember => "err-already-member",
            Self::LeaderTaken => "err-leader-taken",
            Self::NoRoles => "err-no-roles",
            Self::NotMember => "err-not-member",
            Self::EventClosed => "err-event-closed",
            Self::RoleRequired => "err-role-required",
            Self::RoleNotAllowed => "err-role-not-allowed",
            Self::VolunteerCannotDecline => "err-volunteer-cannot-decline",
            Self::MemberCannotVolunteer => "err-member-cannot-volunteer",
            Self::UnknownTimezone(_) => "err-unknown-timezone",
            Self::InvalidDateTime => "err-invalid-datetime",
            Self::LineupFull { .. } => "err-lineup-full",
            Self::AlreadyInLineup => "err-already-in-lineup",
            Self::NotInLineup => "err-not-in-lineup",
            Self::HasLockout => "err-has-lockout",
            Self::LoanNeedsInstance => "err-loan-needs-instance",
            Self::LoanAlreadyAnswered => "err-loan-already-answered",
            Self::NotALoan => "err-not-a-loan",
            Self::AttendanceTooEarly => "err-attendance-too-early",
            Self::PluginUnavailable => "err-plugin-unavailable",
            Self::PluginFailed => "err-plugin-failed",
            Self::MarketplaceUrl => "err-marketplace-url",
            Self::MarketplaceExists => "err-marketplace-exists",
            Self::PluginInstallFailed => "err-plugin-install",
        }
    }

    /// Argumentos para el mensaje de Fluent.
    pub fn fluent_args(&self) -> Vec<(&'static str, String)> {
        match self {
            Self::InvalidValue { field, value } => {
                vec![("field", (*field).to_owned()), ("value", value.clone())]
            }
            Self::Required(field) => vec![("field", (*field).to_owned())],
            Self::TooLong { field, max } => {
                vec![("field", (*field).to_owned()), ("max", max.to_string())]
            }
            Self::WeakPassword { min } => vec![("min", min.to_string())],
            Self::SizeNotAllowed(size) | Self::LineupFull { size } => {
                vec![("size", size.to_string())]
            }
            Self::AlreadyInRosterOfSize { roster_name } => {
                vec![("roster", roster_name.clone())]
            }
            Self::UnknownTimezone(tz) => vec![("tz", tz.clone())],
            _ => Vec::new(),
        }
    }

    /// Código HTTP adecuado.
    pub const fn http_status(&self) -> u16 {
        match self {
            Self::NotFound => 404,
            Self::Forbidden
            | Self::ReadOnlyViewAs
            | Self::AccountPending
            | Self::AccountInactive => 403,
            Self::InvalidCredentials => 401,
            Self::TooManyAttempts => 429,
            Self::PluginUnavailable | Self::PluginFailed => 503,
            _ => 422,
        }
    }
}
