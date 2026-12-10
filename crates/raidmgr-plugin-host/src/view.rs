//! Paneles de plugins ya convertidos a tipos propios del host (la web los pinta con sus plantillas).

use serde::Serialize;

/// Huecos de la web donde un plugin puede pintar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
pub enum Slot {
    GuildPage,
    CharacterPage,
    RosterPage,
    EventPage,
    LineupRow,
    /// Página del plugin en Administración → Plugins (solo GM): aquí va el detalle técnico.
    PluginAdmin,
}

impl Slot {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GuildPage => "guild-page",
            Self::CharacterPage => "character-page",
            Self::RosterPage => "roster-page",
            Self::EventPage => "event-page",
            Self::LineupRow => "lineup-row",
            Self::PluginAdmin => "plugin-admin",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "guild-page" => Self::GuildPage,
            "character-page" => Self::CharacterPage,
            "roster-page" => Self::RosterPage,
            "event-page" => Self::EventPage,
            "lineup-row" => Self::LineupRow,
            "plugin-admin" => Self::PluginAdmin,
            _ => return None,
        })
    }
}

/// Nivel de un badge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum BadgeLevel {
    Info,
    Ok,
    Warn,
    Danger,
}

impl BadgeLevel {
    pub const fn css(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Ok => "ok",
            Self::Warn => "warn",
            Self::Danger => "danger",
        }
    }
}

/// Componente declarativo. Nunca HTML.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum Component {
    Heading(String),
    Text(String),
    Pairs(Vec<(String, String)>),
    Badge {
        label: String,
        level: BadgeLevel,
    },
    Table {
        columns: Vec<String>,
        rows: Vec<Vec<String>>,
    },
    /// Solo http(s): el host descarta cualquier otro esquema.
    Link {
        label: String,
        url: String,
    },
    Button {
        label: String,
        action_id: String,
        payload_json: Option<String>,
        confirm: Option<String>,
    },
}

/// Panel de un plugin listo para pintar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PanelView {
    pub plugin_id: String,
    pub title: String,
    pub components: Vec<Component>,
}

/// ¿Es un enlace seguro (http o https)?
pub fn safe_link(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}
