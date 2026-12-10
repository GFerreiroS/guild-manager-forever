//! Manifiesto `plugin.toml` (ver `docs/ejemplos/plugin.toml`).

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

/// Versión del contrato que entiende este host (`raidmgr:plugin@0.1.x`).
pub const API_VERSION: &str = "0.1";

pub const READ_CAPS: [&str; 8] = [
    "guild",
    "characters",
    "rosters",
    "instances",
    "events",
    "signups",
    "lineup",
    "lockouts",
];
pub const WRITE_CAPS: [&str; 8] = [
    "guild-sync",
    "identity",
    "email",
    "characters",
    "lockouts",
    "signups",
    "attendance",
    "notifications",
];
/// Función que exporta un plugin de correo. Recibe `{"to","subject","text","html"}` en JSON.
pub const EMAIL_FUNCTION: &str = "send-email";

pub const SLOTS: [&str; 7] = [
    "guild-page",
    "character-page",
    "roster-page",
    "event-page",
    "lineup-row",
    "plugin-admin",
    "guild-actions",
];

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ManifestError {
    #[error("plugin.toml no válido: {0}")]
    Parse(String),
    #[error("id no válido «{0}»: debe ser editor/nombre en minúsculas, cifras y guiones")]
    BadId(String),
    #[error("el plugin usa la API {found}; este servidor entiende la {expected}")]
    ApiVersion {
        found: String,
        expected: &'static str,
    },
    #[error("capacidad desconocida: {0}")]
    UnknownCapability(String),
    #[error("hueco de UI desconocido: {0}")]
    UnknownSlot(String),
    #[error("dominio de red no válido: {0}")]
    BadDomain(String),
    #[error("periodo de tarea no válido: {0} (usa por ejemplo 30m, 1h, 1d)")]
    BadSchedule(String),
    #[error("ruta del .wasm no válida: {0}")]
    BadWasmPath(String),
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Manifest {
    pub plugin: PluginInfo,
    #[serde(default)]
    pub permissions: Permissions,
    #[serde(default)]
    pub events: Events,
    #[serde(default)]
    pub schedule: Vec<Schedule>,
    #[serde(default)]
    pub secrets: Secrets,
    #[serde(default)]
    pub config: Option<toml::Value>,
    #[serde(default)]
    pub data: BTreeMap<String, BTreeMap<String, DataDecl>>,
    #[serde(default)]
    pub ui: Ui,
    #[serde(default)]
    pub i18n: Option<toml::Value>,
    #[serde(default)]
    pub exports: Exports,
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(default)]
    pub authors: Vec<String>,
    #[serde(default)]
    pub homepage: Option<String>,
    pub wasm: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Permissions {
    #[serde(default)]
    pub read: Vec<String>,
    #[serde(default)]
    pub write: Vec<String>,
    #[serde(default)]
    pub network: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Events {
    #[serde(default)]
    pub subscribe: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Schedule {
    pub job: String,
    pub every: String,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Secrets {
    #[serde(default)]
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct DataDecl {
    #[serde(default)]
    pub schema: Option<String>,
    #[serde(default)]
    pub private: bool,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Ui {
    #[serde(default)]
    pub slots: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct Exports {
    #[serde(default)]
    pub functions: Vec<String>,
}

fn valid_part(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 40
        && s.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        && !s.starts_with('-')
}

/// `editor/nombre` → carpeta `editor__nombre`.
pub fn folder_name(id: &str) -> String {
    id.replace('/', "__")
}

impl Manifest {
    pub fn parse(text: &str) -> Result<Self, ManifestError> {
        let m: Self = toml::from_str(text).map_err(|e| ManifestError::Parse(e.to_string()))?;
        m.validate()?;
        Ok(m)
    }

    fn validate(&self) -> Result<(), ManifestError> {
        let id = &self.plugin.id;
        match id.split_once('/') {
            Some((editor, name)) if valid_part(editor) && valid_part(name) => {}
            _ => return Err(ManifestError::BadId(id.clone())),
        }
        let major_minor = |v: &str| v.split('.').take(2).collect::<Vec<_>>().join(".");
        if major_minor(&self.plugin.api) != API_VERSION {
            return Err(ManifestError::ApiVersion {
                found: self.plugin.api.clone(),
                expected: API_VERSION,
            });
        }
        for c in &self.permissions.read {
            if !READ_CAPS.contains(&c.as_str()) {
                return Err(ManifestError::UnknownCapability(format!("read:{c}")));
            }
        }
        for c in &self.permissions.write {
            if !WRITE_CAPS.contains(&c.as_str()) {
                return Err(ManifestError::UnknownCapability(format!("write:{c}")));
            }
        }
        for s in &self.ui.slots {
            if !SLOTS.contains(&s.as_str()) {
                return Err(ManifestError::UnknownSlot(s.clone()));
            }
        }
        for d in &self.permissions.network {
            let ok = !d.is_empty()
                && d.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
                && d.contains('.');
            if !ok {
                return Err(ManifestError::BadDomain(d.clone()));
            }
        }
        for s in &self.schedule {
            parse_every(&s.every).ok_or_else(|| ManifestError::BadSchedule(s.every.clone()))?;
        }
        let w = Path::new(&self.plugin.wasm);
        if w.is_absolute()
            || w.components().count() != 1
            || w.extension()
                .is_none_or(|e| !e.eq_ignore_ascii_case("wasm"))
        {
            return Err(ManifestError::BadWasmPath(self.plugin.wasm.clone()));
        }
        Ok(())
    }

    pub fn writes(&self, cap: &str) -> bool {
        self.permissions.write.iter().any(|c| c == cap)
    }

    /// ¿Ofrece login con una cuenta externa (capacidad `write:identity`)?
    pub fn is_identity_provider(&self) -> bool {
        self.writes("identity")
    }

    /// ¿Envía correos para el core (capacidad `write:email` y función exportada `send-email`)?
    pub fn is_email_provider(&self) -> bool {
        self.writes("email") && self.exports.functions.iter().any(|f| f == EMAIL_FUNCTION)
    }

    pub fn reads(&self, cap: &str) -> bool {
        self.permissions.read.iter().any(|c| c == cap)
    }

    pub fn subscribes(&self, kind: &str) -> bool {
        self.events
            .subscribe
            .iter()
            .any(|s| s == kind || s.strip_suffix('*').is_some_and(|p| kind.starts_with(p)))
    }

    pub fn has_slot(&self, slot: &str) -> bool {
        self.ui.slots.iter().any(|s| s == slot)
    }

    /// El host solo permite HTTP saliente a estos dominios (y a sus subdominios no).
    pub fn allows_host(&self, host: &str) -> bool {
        self.permissions
            .network
            .iter()
            .any(|d| d.eq_ignore_ascii_case(host))
    }

    pub fn is_private(&self, kind: &str, key: &str) -> bool {
        self.data
            .get(kind)
            .and_then(|m| m.get(key))
            .is_some_and(|d| d.private)
    }
}

/// `30m`, `1h`, `2d`, `45s` → milisegundos (mínimo un minuto).
pub fn parse_every(s: &str) -> Option<i64> {
    let s = s.trim();
    let (num, unit) = s.split_at(s.find(|c: char| !c.is_ascii_digit())?);
    let n: i64 = num.parse().ok()?;
    let ms = match unit {
        "s" => n * 1000,
        "m" => n * 60_000,
        "h" => n * 3_600_000,
        "d" => n * 86_400_000,
        _ => return None,
    };
    (ms >= 60_000).then_some(ms)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_manifest_is_valid() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/ejemplos/plugin.toml"
        ))
        .unwrap_or_default();
        let m = Manifest::parse(&text);
        assert!(m.is_ok(), "{m:?}");
        let m = m.unwrap_or_else(|_| unreachable!());
        assert!(m.reads("lineup") && !m.reads("signups"));
        assert!(m.subscribes("event.finished"));
        assert!(m.allows_host("forever.warcraftlogs.com") && !m.allows_host("evil.com"));
        assert_eq!(folder_name(&m.plugin.id), "raidmgr__warcraftlogs");
    }

    #[test]
    fn rejects_bad_manifests() {
        let base = |extra: &str, id: &str, api: &str| {
            format!(
                "[plugin]\nid = \"{id}\"\nname = \"x\"\nversion = \"0.1.0\"\napi = \"{api}\"\nwasm = \"x.wasm\"\n{extra}"
            )
        };
        assert!(Manifest::parse(&base("", "a/b", "0.1")).is_ok());
        assert!(matches!(
            Manifest::parse(&base("", "ab", "0.1")),
            Err(ManifestError::BadId(_))
        ));
        assert!(matches!(
            Manifest::parse(&base("", "A/b", "0.1")),
            Err(ManifestError::BadId(_))
        ));
        assert!(matches!(
            Manifest::parse(&base("", "a/b", "1.0")),
            Err(ManifestError::ApiVersion { .. })
        ));
        assert!(matches!(
            Manifest::parse(&base("[permissions]\nwrite = [\"rosters\"]", "a/b", "0.1")),
            Err(ManifestError::UnknownCapability(_))
        ));
        assert!(matches!(
            Manifest::parse(&base(
                "[permissions]\nnetwork = [\"https://x.com\"]",
                "a/b",
                "0.1"
            )),
            Err(ManifestError::BadDomain(_))
        ));
        assert!(matches!(
            Manifest::parse(&base(
                "[[schedule]]\njob = \"j\"\nevery = \"10s\"",
                "a/b",
                "0.1"
            )),
            Err(ManifestError::BadSchedule(_))
        ));
        assert!(matches!(
            Manifest::parse(&base("[ui]\nslots = [\"header\"]", "a/b", "0.1")),
            Err(ManifestError::UnknownSlot(_))
        ));
    }

    #[test]
    fn every() {
        assert_eq!(parse_every("30m"), Some(1_800_000));
        assert_eq!(parse_every("1d"), Some(86_400_000));
        assert_eq!(parse_every("59s"), None);
        assert_eq!(parse_every("x"), None);
    }
}
