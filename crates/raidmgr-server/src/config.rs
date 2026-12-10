//! Configuración: `config.toml` más los secretos del entorno (`RAIDMGR_*`).

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub server: Server,
    #[serde(default)]
    pub database: Database,
    pub guild: Guild,
    #[serde(default)]
    pub security: Security,
    #[serde(default)]
    pub rosters: Rosters,
    #[serde(default)]
    pub events: Events,
    #[serde(default)]
    pub plugins: Plugins,
    #[serde(default)]
    pub i18n: I18n,
    #[serde(default)]
    pub backup: Backup,
    #[serde(default)]
    pub marketplace: Marketplace,
    #[serde(default)]
    pub log: Log,
}

/// Copia de seguridad diaria (D-99).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Backup {
    pub dir: PathBuf,
    /// Cuántas copias diarias se guardan (0 = sin copias).
    pub keep: usize,
}

impl Default for Backup {
    fn default() -> Self {
        Self {
            dir: "data/backups".into(),
            keep: 14,
        }
    }
}

/// Marketplaces de plugins (D-100).
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Marketplace {
    /// Repositorio git del marketplace oficial ("" = ninguno).
    pub official: String,
    /// Copias locales de los marketplaces.
    pub dir: PathBuf,
    /// Tiempo máximo de un `git clone`.
    pub git_timeout_secs: u64,
}

/// Marketplace oficial por defecto (público, se descarga por https sin claves).
pub const OFFICIAL_MARKETPLACE: &str =
    "https://github.com/GFerreiroS/guild-manager-forever-plugins.git";

impl Default for Marketplace {
    fn default() -> Self {
        Self {
            official: OFFICIAL_MARKETPLACE.to_owned(),
            dir: "data/marketplaces".into(),
            git_timeout_secs: 60,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    #[serde(default = "default_bind")]
    pub bind: String,
    pub public_url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Database {
    pub path: PathBuf,
    pub read_pool_size: u32,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guild {
    pub region: String,
    #[serde(default)]
    pub slug: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Security {
    /// Nombres de usuario con rol desarrollador (sin distinguir mayúsculas). Su registro se
    /// activa sin aprobación; regístralos nada más instalar.
    pub developers: Vec<String>,
    pub session_ttl_days: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Rosters {
    pub allowed_sizes: Vec<u32>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Events {
    pub materialize_weeks: u32,
    pub starting_soon_minutes: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Plugins {
    pub dir: PathBuf,
    pub cache_dir: PathBuf,
    pub interactive_timeout_ms: u64,
    pub job_timeout_ms: u64,
    pub memory_limit_mb: u64,
    pub max_http_response_mb: u64,
    pub max_consecutive_failures: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct I18n {
    pub fallback_locale: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Log {
    pub level: String,
    pub format: LogFormat,
}

#[derive(Debug, Clone, Copy, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LogFormat {
    #[default]
    Pretty,
    Json,
}

fn default_bind() -> String {
    "127.0.0.1:8080".to_owned()
}

impl Default for Database {
    fn default() -> Self {
        Self {
            path: "data/raidmgr.db".into(),
            read_pool_size: 4,
        }
    }
}

impl Default for Security {
    fn default() -> Self {
        Self {
            developers: Vec::new(),
            session_ttl_days: 30,
        }
    }
}

impl Default for Rosters {
    fn default() -> Self {
        Self {
            allowed_sizes: vec![10, 20, 40],
        }
    }
}

impl Default for Events {
    fn default() -> Self {
        Self {
            materialize_weeks: 4,
            starting_soon_minutes: 60,
        }
    }
}

impl Default for Plugins {
    fn default() -> Self {
        Self {
            dir: "plugins".into(),
            cache_dir: "data/wasm-cache".into(),
            interactive_timeout_ms: 2000,
            job_timeout_ms: 30_000,
            memory_limit_mb: 64,
            max_http_response_mb: 10,
            max_consecutive_failures: 5,
        }
    }
}

impl Default for I18n {
    fn default() -> Self {
        Self {
            fallback_locale: "en".to_owned(),
        }
    }
}

impl Default for Log {
    fn default() -> Self {
        Self {
            level: "info".to_owned(),
            format: LogFormat::Pretty,
        }
    }
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("no se pudo leer {}", path.display()))?;
        Self::parse(&text).with_context(|| format!("configuración no válida en {}", path.display()))
    }

    pub fn parse(text: &str) -> Result<Self> {
        let cfg: Self = toml::from_str(text)?;
        cfg.validate()?;
        Ok(cfg)
    }

    fn validate(&self) -> Result<()> {
        if self.guild.region.parse::<raidmgr_domain::Region>().is_err() {
            bail!("guild.region debe ser eu, us, kr o tw");
        }
        if !(self.server.public_url.starts_with("http://")
            || self.server.public_url.starts_with("https://"))
        {
            bail!("server.public_url debe empezar por http:// o https://");
        }
        if self.rosters.allowed_sizes.is_empty() {
            bail!("rosters.allowed_sizes no puede estar vacío");
        }
        if !raidmgr_domain::LOCALES.contains(&self.i18n.fallback_locale.as_str()) {
            bail!(
                "i18n.fallback_locale debe ser uno de {:?}",
                raidmgr_domain::LOCALES
            );
        }
        for d in &self.security.developers {
            if raidmgr_domain::account::validate_username(d.trim()).is_err() {
                bail!("security.developers: «{d}» no es un nombre de usuario válido");
            }
        }
        if self.security.session_ttl_days < 1 {
            bail!("security.session_ttl_days debe ser al menos 1");
        }
        Ok(())
    }
}

/// Secretos que llegan por el entorno (nunca por `config.toml`).
pub struct Secrets {
    pub secret_key: Option<raidmgr_plugin_host::SecretKey>,
}

impl Secrets {
    pub fn from_env() -> Result<Self> {
        let secret_key = match std::env::var("RAIDMGR_SECRET_KEY") {
            Ok(v) if !v.trim().is_empty() => Some(
                raidmgr_plugin_host::SecretKey::from_base64(&v).context("RAIDMGR_SECRET_KEY")?,
            ),
            _ => None,
        };
        Ok(Self { secret_key })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_config_is_valid() {
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../config.example.toml"
        ))
        .unwrap_or_default();
        let cfg = Config::parse(&text);
        assert!(cfg.is_ok(), "{cfg:?}");
    }

    #[test]
    fn minimal_config_uses_defaults() {
        let cfg = Config::parse(
            "[server]\npublic_url = \"http://localhost:8080\"\n[guild]\nregion = \"eu\"\n",
        );
        assert!(
            cfg.as_ref().is_ok_and(
                |c| c.rosters.allowed_sizes == [10, 20, 40] && c.database.read_pool_size == 4
            ),
            "{cfg:?}"
        );
    }

    #[test]
    fn rejects_bad_values() {
        assert!(Config::parse("[server]\npublic_url = \"x\"\n[guild]\nregion = \"eu\"\n").is_err());
        assert!(
            Config::parse("[server]\npublic_url = \"http://a\"\n[guild]\nregion = \"cn\"\n")
                .is_err()
        );
        assert!(
            Config::parse(
                "[server]\npublic_url = \"http://a\"\nunknown = 1\n[guild]\nregion = \"eu\"\n"
            )
            .is_err()
        );
        assert!(
            Config::parse(
                "[server]\npublic_url = \"http://a\"\n[guild]\nregion = \"eu\"\n[security]\ndevelopers = [\"con espacio\"]\n"
            )
            .is_err()
        );
        // La sección [battlenet] ya no existe: Battle.net es un plugin.
        assert!(
            Config::parse(
                "[server]\npublic_url = \"http://a\"\n[guild]\nregion = \"eu\"\n[battlenet]\nclient_id = \"x\"\n"
            )
            .is_err()
        );
    }
}
