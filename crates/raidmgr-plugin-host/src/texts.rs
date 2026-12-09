//! Textos Fluent propios de cada plugin (D-75): `<carpeta del plugin>/<[i18n].dir>/<idioma>/*.ftl`.
//!
//! Hoy se usan para los avisos que crea un plugin (`notify-user`): el core guarda la clave
//! `plugin-<editor>-<nombre>-<kind>` y la web busca `<kind>` en los textos del plugin. Lo que
//! devuelven se muestra siempre escapado: un plugin no puede colar HTML.

use std::path::Path;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource, FluentValue};
use tracing::warn;

/// Tamaño máximo de un `.ftl` de plugin.
const MAX_FILE_BYTES: u64 = 256 * 1024;

#[derive(Default)]
pub(crate) struct Texts {
    bundles: Vec<(String, FluentBundle<FluentResource>)>,
}

impl Texts {
    /// Lee los textos de `dir` (una subcarpeta por idioma). Lo que no se pueda leer se avisa y
    /// se ignora: un texto roto no impide cargar el plugin.
    pub fn load(plugin_id: &str, dir: &Path) -> Self {
        let mut bundles = Vec::new();
        let Ok(langs) = std::fs::read_dir(dir) else {
            return Self::default();
        };
        for lang_dir in langs.flatten() {
            let path = lang_dir.path();
            let Some(lang) = path.file_name().and_then(|n| n.to_str()).map(str::to_owned) else {
                continue;
            };
            let Ok(id) = lang.parse::<unic_langid::LanguageIdentifier>() else {
                continue;
            };
            let Ok(files) = std::fs::read_dir(&path) else {
                continue;
            };
            let mut bundle = FluentBundle::new_concurrent(vec![id]);
            bundle.set_use_isolating(false);
            for f in files.flatten() {
                let file = f.path();
                if file.extension().and_then(|e| e.to_str()) != Some("ftl")
                    || f.metadata().map_or(true, |m| m.len() > MAX_FILE_BYTES)
                {
                    continue;
                }
                let Ok(source) = std::fs::read_to_string(&file) else {
                    continue;
                };
                let res = FluentResource::try_new(source).unwrap_or_else(|(res, errors)| {
                    warn!(plugin = %plugin_id, file = %file.display(), errors = errors.len(), "textos del plugin con errores");
                    res
                });
                if bundle.add_resource(res).is_err() {
                    warn!(plugin = %plugin_id, file = %file.display(), "claves repetidas en los textos del plugin");
                }
            }
            bundles.push((lang, bundle));
        }
        // Orden estable: la reserva es el primer idioma por nombre si no hay inglés.
        bundles.sort_by(|a, b| a.0.cmp(&b.0));
        Self { bundles }
    }

    /// Texto de `key` en `lang` (o en inglés, o en el primer idioma que lo tenga).
    pub fn get(&self, lang: &str, key: &str, args: &[(&str, String)]) -> Option<String> {
        let order = self
            .bundles
            .iter()
            .filter(|(l, _)| l == lang)
            .chain(self.bundles.iter().filter(|(l, _)| l == "en"))
            .chain(self.bundles.iter());
        let mut fargs = FluentArgs::new();
        for (k, v) in args {
            fargs.set(*k, FluentValue::from(v.clone()));
        }
        for (_, bundle) in order {
            let Some(pattern) = bundle.get_message(key).and_then(|m| m.value()) else {
                continue;
            };
            let mut errors = Vec::new();
            let text = bundle.format_pattern(pattern, Some(&fargs), &mut errors);
            return Some(text.into_owned());
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_english_then_any_language() {
        let dir = std::env::temp_dir().join(format!("raidmgr-texts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for (lang, body) in [
            ("en", "hello = Hello { $name }\nonly-en = English\n"),
            ("es", "hello = Hola { $name }\n"),
            ("de", "only-de = Deutsch\n"),
        ] {
            std::fs::create_dir_all(dir.join(lang)).unwrap_or_default();
            std::fs::write(dir.join(lang).join("main.ftl"), body).unwrap_or_default();
        }
        let t = Texts::load("x/y", &dir);
        let name = [("name", "Ana".to_owned())];
        assert_eq!(t.get("es", "hello", &name).as_deref(), Some("Hola Ana"));
        assert_eq!(t.get("es", "only-en", &[]).as_deref(), Some("English"));
        assert_eq!(t.get("fr", "only-de", &[]).as_deref(), Some("Deutsch"));
        assert_eq!(t.get("es", "missing", &[]), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
