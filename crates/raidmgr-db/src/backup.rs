//! Copia de seguridad diaria (D-99): una copia completa y consistente de la base de datos al
//! día (`VACUUM INTO`, no para el servidor), en una carpeta, guardando las últimas N.
//!
//! Nombre: `raidmgr-AAAA-MM-DD.db` (fecha UTC). Para restaurar basta con parar el servidor y
//! poner esa copia en lugar de `raidmgr.db`.

use std::path::{Path, PathBuf};

use crate::{Db, DbError, DbResult};

const PREFIX: &str = "raidmgr-";
const SUFFIX: &str = ".db";

/// Última copia hecha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Latest {
    pub file: String,
    /// Cuándo se hizo (ms UTC, la fecha del archivo).
    pub at_ms: i64,
    /// Cuántas copias hay guardadas.
    pub count: usize,
}

fn io(e: &std::io::Error) -> DbError {
    DbError::Io(e.to_string())
}

fn day(now_ms: i64) -> String {
    jiff::Timestamp::from_millisecond(now_ms).map_or_else(
        |_| "1970-01-01".to_owned(),
        |t| t.strftime("%Y-%m-%d").to_string(),
    )
}

/// Copias que hay en `dir`, de la más antigua a la más nueva.
fn list(dir: &Path) -> DbResult<Vec<PathBuf>> {
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| io(&e))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(PREFIX) && n.ends_with(SUFFIX))
        })
        .collect();
    out.sort();
    Ok(out)
}

/// Hace la copia de hoy si no existe y borra las que sobran (deja `keep`). Devuelve la ruta de
/// la copia nueva, o `None` si la de hoy ya estaba o `keep` es 0 (copias desactivadas).
pub async fn daily(db: &Db, dir: &Path, keep: usize, now_ms: i64) -> DbResult<Option<PathBuf>> {
    if keep == 0 {
        return Ok(None);
    }
    std::fs::create_dir_all(dir).map_err(|e| io(&e))?;
    let path = dir.join(format!("{PREFIX}{}{SUFFIX}", day(now_ms)));
    let made = if path.exists() {
        None
    } else {
        // A un archivo temporal y luego se renombra: nunca queda una copia a medias con el
        // nombre bueno (p. ej. si se apaga a mitad).
        let tmp = dir.join(".raidmgr-backup.tmp");
        if tmp.exists() {
            std::fs::remove_file(&tmp).map_err(|e| io(&e))?;
        }
        let tmp_str = tmp.to_string_lossy().into_owned();
        sqlx::query("VACUUM INTO ?")
            .bind(&tmp_str)
            .execute(db.write_pool())
            .await?;
        std::fs::rename(&tmp, &path).map_err(|e| io(&e))?;
        Some(path)
    };
    let all = list(dir)?;
    let extra = all.len().saturating_sub(keep);
    for old in all.iter().take(extra) {
        std::fs::remove_file(old).map_err(|e| io(&e))?;
    }
    Ok(made)
}

/// La última copia, si hay alguna (para enseñarla al GM).
pub fn latest(dir: &Path) -> DbResult<Option<Latest>> {
    let all = list(dir)?;
    let Some(last) = all.last() else {
        return Ok(None);
    };
    let at_ms = std::fs::metadata(last)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    Ok(Some(Latest {
        file: last
            .file_name()
            .map_or_default(|n| n.to_string_lossy().into_owned()),
        at_ms,
        count: all.len(),
    }))
}
