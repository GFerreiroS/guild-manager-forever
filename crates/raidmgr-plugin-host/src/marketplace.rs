//! Marketplaces de plugins (D-100, D-101): repositorios git con un catálogo de plugins ya
//! compilados. El core solo habla con git cuando el GM lo pide (añadir o actualizar un
//! catálogo); instalar copia la carpeta del catálogo en `plugins/` y la carga en caliente.
//!
//! Formato del repositorio:
//!
//! ```text
//! marketplace.toml              [marketplace] name, description (opcional)
//! dist/<editor>__<nombre>/      plugin.toml + el .wasm + locales/ (opcional)
//! ```

use std::path::{Component as PathPart, Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::manifest::{Manifest, folder_name};

/// Tope de lo que se copia de un plugin al instalarlo (wasm + textos).
const MAX_PLUGIN_BYTES: u64 = 64 << 20;
/// Tope de plugins que se leen de un catálogo.
const MAX_ENTRIES: usize = 500;
/// Tope del mensaje de error de git que se guarda y se enseña.
const GIT_ERROR_MAX: usize = 300;

#[derive(Debug, thiserror::Error)]
pub enum MarketError {
    /// La URL no es de git por https, ssh o `git@host:ruta`.
    #[error("URL de marketplace no válida")]
    BadUrl,
    #[error("git: {0}")]
    Git(String),
    #[error("git tardó demasiado")]
    Timeout,
    #[error("el catálogo no tiene ese plugin")]
    NotInCatalog,
    #[error("plugin no válido: {0}")]
    BadPlugin(String),
    #[error("E/S: {0}")]
    Io(#[from] std::io::Error),
}

/// ¿URL de git aceptable? https://, ssh:// o `usuario@host:ruta`; `file://` solo si
/// `allow_local` (tests). Nunca credenciales en la URL (se guardaría en la BD), espacios,
/// opciones (`-…`) ni transportes raros (`ext::`).
pub fn validate_url(url: &str, allow_local: bool) -> Result<(), MarketError> {
    let url = url.trim();
    if url.is_empty()
        || url.len() > 500
        || url.starts_with('-')
        || url.chars().any(|c| c.is_whitespace() || c.is_control())
        || url.contains("::")
    {
        return Err(MarketError::BadUrl);
    }
    let host_ok = |h: &str| {
        !h.is_empty()
            && h.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':' | '[' | ']'))
    };
    if let Some(rest) = url.strip_prefix("https://") {
        let (host, path) = rest.split_once('/').ok_or(MarketError::BadUrl)?;
        // Sin usuario ni token en la URL.
        if host_ok(host) && !path.is_empty() {
            return Ok(());
        }
    } else if let Some(rest) = url.strip_prefix("ssh://") {
        let (auth, path) = rest.split_once('/').ok_or(MarketError::BadUrl)?;
        let host = auth
            .rsplit_once('@')
            .map_or(auth, |(user, h)| if user.contains(':') { "" } else { h });
        if host_ok(host) && !path.is_empty() {
            return Ok(());
        }
    } else if let Some(rest) = url.strip_prefix("file://") {
        if allow_local && rest.starts_with('/') {
            return Ok(());
        }
    } else if let Some((user, rest)) = url.split_once('@') {
        // Forma corta de ssh: git@github.com:editor/repo.git
        let (host, path) = rest.split_once(':').ok_or(MarketError::BadUrl)?;
        let user_ok = !user.is_empty()
            && user
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'));
        if user_ok && host_ok(host) && !host.contains(':') && !path.is_empty() {
            return Ok(());
        }
    }
    Err(MarketError::BadUrl)
}

/// Clona (`--depth 1`) el repositorio en `dest`, sustituyendo lo que hubiera. Nunca pregunta
/// credenciales (sin terminal) y se corta a los `timeout`.
pub async fn fetch(
    url: &str,
    dest: &Path,
    timeout: Duration,
    allow_local: bool,
) -> Result<(), MarketError> {
    validate_url(url, allow_local)?;
    let parent = dest.parent().ok_or(MarketError::BadUrl)?;
    std::fs::create_dir_all(parent)?;
    let name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or(MarketError::BadUrl)?;
    let tmp = parent.join(format!(".{name}.tmp"));
    remove_dir_if_exists(&tmp)?;
    let mut cmd = tokio::process::Command::new("git");
    cmd.args([
        "-c",
        "core.symlinks=false",
        "-c",
        "core.hooksPath=/dev/null",
    ])
    .args(["-c", "submodule.recurse=false"])
    .args([
        "-c",
        if allow_local {
            "protocol.file.allow=always"
        } else {
            "protocol.file.allow=never"
        },
    ])
    .args([
        "clone",
        "--depth",
        "1",
        "--single-branch",
        "--no-tags",
        "--quiet",
        "--",
    ])
    .arg(url.trim())
    .arg(&tmp)
    .env("GIT_TERMINAL_PROMPT", "0")
    .env("GIT_ASKPASS", "true")
    .env("SSH_ASKPASS", "true")
    .stdin(Stdio::null())
    .stdout(Stdio::null())
    .stderr(Stdio::piped())
    .kill_on_drop(true);
    if std::env::var_os("GIT_SSH_COMMAND").is_none() {
        cmd.env(
            "GIT_SSH_COMMAND",
            "ssh -o BatchMode=yes -o StrictHostKeyChecking=accept-new",
        );
    }
    let Ok(out) = tokio::time::timeout(timeout, cmd.output()).await else {
        remove_dir_if_exists(&tmp)?;
        return Err(MarketError::Timeout);
    };
    let out = out?;
    if !out.status.success() {
        remove_dir_if_exists(&tmp)?;
        let msg = String::from_utf8_lossy(&out.stderr);
        let msg = msg
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("");
        return Err(MarketError::Git(msg.chars().take(GIT_ERROR_MAX).collect()));
    }
    remove_dir_if_exists(dest)?;
    std::fs::rename(&tmp, dest)?;
    Ok(())
}

fn remove_dir_if_exists(dir: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Un plugin del catálogo.
#[derive(Debug, Clone)]
pub struct Entry {
    /// Carpeta en `dist/` (`<editor>__<nombre>`).
    pub folder: String,
    pub manifest: Manifest,
    pub sha256: String,
}

/// Catálogo leído de una copia local del repositorio.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub name: Option<String>,
    pub description: Option<String>,
    pub entries: Vec<Entry>,
    /// Carpetas de `dist/` que no se pudieron leer, con el motivo.
    pub broken: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct MarketplaceFile {
    marketplace: Option<MarketplaceMeta>,
}

#[derive(Deserialize)]
struct MarketplaceMeta {
    name: Option<String>,
    description: Option<String>,
}

/// ¿Ruta relativa sin `..` ni raíz? (para el `.wasm` y los textos de un manifiesto)
fn plain_relative(p: &str) -> bool {
    !p.is_empty()
        && Path::new(p)
            .components()
            .all(|c| matches!(c, PathPart::Normal(_)))
}

pub(crate) fn read_entry(dir: &Path, folder: &str) -> Result<Entry, MarketError> {
    let text = std::fs::read_to_string(dir.join("plugin.toml"))
        .map_err(|e| MarketError::BadPlugin(format!("plugin.toml: {e}")))?;
    let manifest = Manifest::parse(&text).map_err(|e| MarketError::BadPlugin(e.to_string()))?;
    if folder != folder_name(&manifest.plugin.id) {
        return Err(MarketError::BadPlugin(format!(
            "la carpeta debe llamarse {}",
            folder_name(&manifest.plugin.id)
        )));
    }
    if !plain_relative(&manifest.plugin.wasm) {
        return Err(MarketError::BadPlugin("ruta del .wasm".into()));
    }
    let bytes = std::fs::read(dir.join(&manifest.plugin.wasm))
        .map_err(|e| MarketError::BadPlugin(format!("{}: {e}", manifest.plugin.wasm)))?;
    Ok(Entry {
        folder: folder.to_owned(),
        sha256: hex::encode(Sha256::digest(&bytes)),
        manifest,
    })
}

/// Lee el catálogo de la copia local `repo`. `None` si aún no se ha descargado.
pub fn read_catalog(repo: &Path) -> Result<Option<Catalog>, MarketError> {
    if !repo.is_dir() {
        return Ok(None);
    }
    let mut cat = Catalog::default();
    if let Ok(text) = std::fs::read_to_string(repo.join("marketplace.toml"))
        && let Ok(MarketplaceFile {
            marketplace: Some(m),
        }) = toml::from_str::<MarketplaceFile>(&text)
    {
        cat.name = m.name.map(|s| s.chars().take(100).collect());
        cat.description = m.description.map(|s| s.chars().take(500).collect());
    }
    let dist = repo.join("dist");
    if !dist.is_dir() {
        return Ok(Some(cat));
    }
    let mut dirs: Vec<(String, PathBuf)> = std::fs::read_dir(&dist)?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_str()?.to_owned();
            (!name.starts_with('.')).then(|| (name, e.path()))
        })
        .collect();
    dirs.sort();
    for (folder, dir) in dirs.into_iter().take(MAX_ENTRIES) {
        match read_entry(&dir, &folder) {
            Ok(e) => cat.entries.push(e),
            Err(e) => cat.broken.push((folder, e.to_string())),
        }
    }
    Ok(Some(cat))
}

/// Copia `src` (carpeta de un plugin del catálogo) en `dest`, solo archivos normales y
/// carpetas, con un tope de tamaño. `dest` no debe existir.
pub(crate) fn copy_plugin(src: &Path, dest: &Path) -> Result<(), MarketError> {
    fn walk(src: &Path, dest: &Path, total: &mut u64, depth: u32) -> Result<(), MarketError> {
        if depth > 8 {
            return Err(MarketError::BadPlugin("demasiadas carpetas".into()));
        }
        std::fs::create_dir_all(dest)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            let t = e.file_type()?;
            let (from, to) = (e.path(), dest.join(e.file_name()));
            if t.is_dir() {
                walk(&from, &to, total, depth + 1)?;
            } else if t.is_file() {
                *total += e.metadata()?.len();
                if *total > MAX_PLUGIN_BYTES {
                    return Err(MarketError::BadPlugin("demasiado grande".into()));
                }
                std::fs::copy(&from, &to)?;
            }
            // Enlaces simbólicos y demás: se ignoran.
        }
        Ok(())
    }
    walk(src, dest, &mut 0, 0)
}

#[cfg(test)]
mod tests {
    use super::validate_url;

    #[test]
    fn accepts_only_plain_git_urls() {
        for ok in [
            "https://github.com/GFerreiroS/guild-manager-forever-plugins.git",
            "https://git.example.com:8443/a/b",
            "git@github.com:GFerreiroS/guild-manager-forever-plugins.git",
            "ssh://git@github.com/a/b.git",
            "ssh://github.com:2222/a/b.git",
        ] {
            assert!(validate_url(ok, false).is_ok(), "{ok}");
        }
        for bad in [
            "",
            "http://github.com/a/b",
            "https://user:token@github.com/a/b",
            "https://github.com",
            "-uhttps://x/y",
            "ext::sh -c touch% /tmp/x",
            "https://github.com/a b",
            "file:///srv/repo",
            "/srv/repo",
            "git@github.com",
            "git@github.com:",
            "ssh://user:pw@github.com/a/b",
        ] {
            assert!(validate_url(bad, false).is_err(), "{bad}");
        }
        assert!(validate_url("file:///srv/repo", true).is_ok());
    }
}
