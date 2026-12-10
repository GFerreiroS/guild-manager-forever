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
    /// Cabecera de la pestaña Guild: solo botones.
    GuildActions,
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
            Self::GuildActions => "guild-actions",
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
            "guild-actions" => Self::GuildActions,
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
        state: ButtonState,
    },
}

/// Estado de un botón de plugin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub enum ButtonState {
    Ready,
    /// Trabajando: la web enseña la animación de sincronizar.
    Busy,
    /// Desactivado; segundos que faltan (la web los cuenta hacia atrás).
    Wait(u32),
}

impl ButtonState {
    pub const fn is_ready(self) -> bool {
        matches!(self, Self::Ready)
    }

    pub const fn is_busy(self) -> bool {
        matches!(self, Self::Busy)
    }

    /// Segundos de espera, si los hay.
    pub const fn wait(self) -> Option<u32> {
        match self {
            Self::Wait(s) => Some(s),
            _ => None,
        }
    }

    /// "m:ss" para la cuenta atrás (la web la sigue actualizando cada segundo).
    pub fn clock(self) -> String {
        let s = self.wait().unwrap_or(0);
        format!("{}:{:02}", s / 60, s % 60)
    }

    /// El mismo estado `elapsed` segundos después (para un panel guardado).
    #[must_use]
    pub fn aged(self, elapsed: u32) -> Self {
        match self {
            Self::Wait(s) if s > elapsed => Self::Wait(s - elapsed),
            Self::Wait(_) => Self::Ready,
            other => other,
        }
    }
}

impl PanelView {
    /// El panel tal como estaría `elapsed` segundos después (cuentas atrás de los botones).
    #[must_use]
    pub fn aged(mut self, elapsed: u32) -> Self {
        for c in &mut self.components {
            if let Component::Button { state, .. } = c {
                *state = state.aged(elapsed);
            }
        }
        self
    }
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

#[cfg(test)]
mod tests {
    use super::ButtonState;

    #[test]
    fn button_countdown_ages_and_formats() {
        assert_eq!(ButtonState::Wait(300).clock(), "5:00");
        assert_eq!(ButtonState::Wait(61).clock(), "1:01");
        assert_eq!(ButtonState::Wait(300).aged(10), ButtonState::Wait(290));
        assert_eq!(ButtonState::Wait(5).aged(10), ButtonState::Ready);
        assert_eq!(ButtonState::Busy.aged(10), ButtonState::Busy);
    }
}
