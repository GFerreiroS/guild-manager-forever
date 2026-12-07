//! Textos de la interfaz con Fluent (`locales/<idioma>/*.ftl`, embebidos al compilar).
//!
//! Idioma: el del usuario → el por defecto de la guild → el de reserva de la configuración.

use std::borrow::Cow;
use std::collections::HashMap;

use fluent_templates::fluent_bundle::FluentValue;
use fluent_templates::{LanguageIdentifier, Loader};

fluent_templates::static_loader! {
    static LOCALES = {
        locales: "../../locales",
        fallback_language: "en",
        customise: |bundle| bundle.set_use_isolating(false),
    };
}

/// Traductor para un idioma.
#[derive(Debug, Clone)]
pub struct Tr {
    pub lang: &'static str,
    id: LanguageIdentifier,
}

impl Tr {
    /// Idioma soportado más parecido (cae a `en`).
    pub fn new(lang: &str) -> Self {
        let code = raidmgr_domain::LOCALES
            .iter()
            .find(|l| {
                lang.eq_ignore_ascii_case(l)
                    || lang.to_ascii_lowercase().starts_with(&format!("{l}-"))
            })
            .copied()
            .unwrap_or("en");
        // Los códigos de LOCALES son identificadores válidos.
        let id = code.parse().unwrap_or_default();
        Self { lang: code, id }
    }

    /// Primer idioma soportado de una cabecera `Accept-Language`.
    pub fn from_accept_language(header: &str) -> Option<&'static str> {
        header.split(',').find_map(|part| {
            let tag = part.split(';').next()?.trim().to_ascii_lowercase();
            raidmgr_domain::LOCALES
                .iter()
                .find(|l| tag == **l || tag.starts_with(&format!("{l}-")))
                .copied()
        })
    }

    /// Texto de una clave. Si falta, se devuelve la propia clave (visible en desarrollo).
    pub fn t(&self, key: &str) -> String {
        LOCALES
            .try_lookup(&self.id, key)
            .unwrap_or_else(|| key.to_owned())
    }

    /// Texto con argumentos.
    pub fn ta(&self, key: &str, args: &[(&str, String)]) -> String {
        let map: HashMap<Cow<'static, str>, FluentValue> = args
            .iter()
            .map(|(k, v)| (Cow::Owned((*k).to_owned()), FluentValue::from(v.clone())))
            .collect();
        LOCALES
            .try_lookup_with_args(&self.id, key, &map)
            .unwrap_or_else(|| key.to_owned())
    }

    /// Un argumento.
    pub fn t1(&self, key: &str, name: &str, value: &(impl ToString + ?Sized)) -> String {
        self.ta(key, &[(name, value.to_string())])
    }

    /// Mensaje de un error de dominio.
    pub fn error(&self, e: &raidmgr_domain::DomainError) -> String {
        let args = e.fluent_args();
        let args: Vec<(&str, String)> = args.into_iter().collect();
        self.ta(e.fluent_key(), &args)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_language() {
        assert_eq!(Tr::new("es").lang, "es");
        assert_eq!(Tr::new("pt-BR").lang, "pt");
        assert_eq!(Tr::new("xx").lang, "en");
        assert_eq!(
            Tr::from_accept_language("fr-CH, fr;q=0.9, en;q=0.8"),
            Some("fr")
        );
        assert_eq!(Tr::from_accept_language("zh"), None);
    }

    /// Claves definidas en los `.ftl` de un idioma.
    fn file_keys(lang: &str) -> std::collections::BTreeSet<String> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../locales")
            .join(lang);
        let mut out = std::collections::BTreeSet::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let text = std::fs::read_to_string(entry.path()).unwrap_or_default();
            for line in text.lines() {
                if let Some((k, _)) = line.split_once(" =")
                    && !k.starts_with(char::is_whitespace)
                    && !k.starts_with('#')
                    && !k.is_empty()
                {
                    out.insert(k.trim().to_owned());
                }
            }
        }
        out
    }

    #[test]
    fn es_and_en_have_the_same_keys() {
        let keys = file_keys;
        let es = keys("es");
        let en = keys("en");
        assert!(!es.is_empty());
        let missing_en: Vec<_> = es.difference(&en).collect();
        let missing_es: Vec<_> = en.difference(&es).collect();
        assert!(missing_en.is_empty(), "faltan en en: {missing_en:?}");
        assert!(missing_es.is_empty(), "faltan en es: {missing_es:?}");
    }

    #[test]
    fn every_domain_error_has_text() {
        use raidmgr_domain::DomainError as E;
        let tr = Tr::new("es");
        for e in [
            E::NotFound,
            E::LeaderTaken,
            E::AlreadyInRosterOfSize {
                roster_name: "A".into(),
            },
            E::LineupFull { size: 20 },
        ] {
            assert_ne!(tr.error(&e), e.fluent_key(), "{e:?}");
        }
        assert!(
            tr.error(&E::AlreadyInRosterOfSize {
                roster_name: "Núcleo".into()
            })
            .contains("Núcleo")
        );
    }

    /// Toda clave literal de plantillas y código, más las de enumeraciones, existe en es y en.
    #[test]
    fn every_used_key_exists() {
        use raidmgr_domain::{
            Attendance, ClaimStatus, EventStatus, GrantMode, GuildRole, LoanStatus, LockoutSource,
            MgmtRole, ProposalStatus, Role, SignupStatus,
        };
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut used = std::collections::BTreeSet::new();
        let mut files: Vec<std::path::PathBuf> = Vec::new();
        for dir in ["templates", "src", "src/routes"] {
            for e in std::fs::read_dir(root.join(dir))
                .into_iter()
                .flatten()
                .flatten()
            {
                if e.path().is_file() {
                    files.push(e.path());
                }
            }
        }
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for call in [".t(\"", ".t1(\"", ".page(\"", ".ta(\""] {
                for part in text.split(call).skip(1) {
                    let key: String = part
                        .chars()
                        .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || *c == '-')
                        .collect();
                    if part[key.len()..].starts_with('"') && key.contains('-') {
                        used.insert(key);
                    }
                }
            }
        }
        let enums: Vec<(&str, Vec<&str>)> = vec![
            ("role", Role::ALL.iter().map(|v| v.as_str()).collect()),
            ("role-short", Role::ALL.iter().map(|v| v.as_str()).collect()),
            ("mgmt", MgmtRole::ALL.iter().map(|v| v.as_str()).collect()),
            (
                "guild-role",
                GuildRole::ALL.iter().map(|v| v.as_str()).collect(),
            ),
            (
                "status",
                SignupStatus::ALL.iter().map(|v| v.as_str()).collect(),
            ),
            (
                "claim",
                ClaimStatus::ALL.iter().map(|v| v.as_str()).collect(),
            ),
            ("loan", LoanStatus::ALL.iter().map(|v| v.as_str()).collect()),
            (
                "attendance",
                Attendance::ALL.iter().map(|v| v.as_str()).collect(),
            ),
            (
                "event-status",
                EventStatus::ALL.iter().map(|v| v.as_str()).collect(),
            ),
            (
                "source",
                LockoutSource::ALL.iter().map(|v| v.as_str()).collect(),
            ),
            ("grant", GrantMode::ALL.iter().map(|v| v.as_str()).collect()),
            (
                "proposal",
                ProposalStatus::ALL.iter().map(|v| v.as_str()).collect(),
            ),
            ("actor", vec!["user", "plugin", "system"]),
            ("lang", raidmgr_domain::LOCALES.to_vec()),
        ];
        for (prefix, values) in enums {
            for v in values {
                used.insert(format!("{prefix}-{}", v.replace('_', "-")));
            }
        }
        for i in [1, 2, 3, 4, 5, 6, 7, 8, 9, 11] {
            used.insert(format!("class-{i}"));
        }
        for i in 1..=7 {
            used.insert(format!("wd-{i}"));
            used.insert(format!("wd-long-{i}"));
        }
        for i in 1..=12 {
            used.insert(format!("mo-{i}"));
        }
        for lang in ["es", "en"] {
            let defined = file_keys(lang);
            let missing: Vec<_> = used.iter().filter(|k| !defined.contains(*k)).collect();
            assert!(missing.is_empty(), "faltan en {lang}: {missing:?}");
        }
    }
}
