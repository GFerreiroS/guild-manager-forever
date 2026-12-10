//! Marketplaces de plugins (D-100): repositorios git de los que el GM instala plugins.
//! Aquí solo se guarda la lista y el resultado de la última descarga; la copia local y el
//! catálogo los maneja el host de plugins.

use raidmgr_domain::DomainError;
use serde_json::json;
use sqlx::SqlitePool;

use crate::{DbResult, Tx, audit};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Marketplace {
    pub id: i64,
    pub url: String,
    pub official: bool,
    pub name: Option<String>,
    pub description: Option<String>,
    pub added_at: i64,
    pub fetched_at: Option<i64>,
    pub fetch_error: Option<String>,
}

macro_rules! select_marketplace {
    ($tail:literal $(, $arg:expr)*) => {
        sqlx::query_as!(
            Marketplace,
            r#"SELECT id AS "id!", url, official AS "official: bool", name, description, added_at,
                      fetched_at, fetch_error
               FROM marketplace "# + $tail
            $(, $arg)*
        )
    };
}

/// Todos, el oficial primero.
pub async fn list(pool: &SqlitePool) -> DbResult<Vec<Marketplace>> {
    Ok(select_marketplace!("ORDER BY official DESC, id")
        .fetch_all(pool)
        .await?)
}

pub async fn get(pool: &SqlitePool, id: i64) -> DbResult<Option<Marketplace>> {
    Ok(select_marketplace!("WHERE id = ?", id)
        .fetch_optional(pool)
        .await?)
}

/// Deja como oficial la URL de `config.toml` (o ninguno si es `None`). Al arrancar.
/// Si la URL ya estaba como marketplace añadido, pasa a ser el oficial.
pub async fn ensure_official(tx: &mut Tx<'_>, url: Option<&str>) -> DbResult<()> {
    let now = tx.now;
    let current = sqlx::query_scalar!("SELECT url FROM marketplace WHERE official = 1")
        .fetch_optional(&mut *tx.tx)
        .await?;
    if current.as_deref() == url {
        return Ok(());
    }
    sqlx::query!("UPDATE marketplace SET official = 0 WHERE official = 1")
        .execute(&mut *tx.tx)
        .await?;
    if let Some(url) = url {
        sqlx::query!(
            "INSERT INTO marketplace (url, official, added_at) VALUES (?, 1, ?)
             ON CONFLICT (url) DO UPDATE SET official = 1",
            url,
            now
        )
        .execute(&mut *tx.tx)
        .await?;
    }
    audit::record(
        tx,
        "marketplace.official",
        "marketplace",
        "official",
        current.map(|u| json!({ "url": u })).as_ref(),
        url.map(|u| json!({ "url": u })).as_ref(),
    )
    .await
}

/// Añade un marketplace (la URL ya validada). Devuelve su id.
pub async fn add(tx: &mut Tx<'_>, url: &str) -> DbResult<i64> {
    let exists = sqlx::query_scalar!("SELECT id FROM marketplace WHERE url = ?", url)
        .fetch_optional(&mut *tx.tx)
        .await?;
    if exists.is_some() {
        return Err(DomainError::MarketplaceExists.into());
    }
    let (now, by) = (tx.now, tx.actor.user_id());
    let id = sqlx::query!(
        "INSERT INTO marketplace (url, added_by, added_at) VALUES (?, ?, ?)",
        url,
        by,
        now
    )
    .execute(&mut *tx.tx)
    .await?
    .last_insert_rowid();
    audit::record(
        tx,
        "marketplace.add",
        "marketplace",
        id,
        None,
        Some(&json!({ "url": url })),
    )
    .await?;
    Ok(id)
}

/// Quita un marketplace añadido. El oficial no se quita (se cambia en `config.toml`).
/// Los plugins instalados desde él siguen instalados.
pub async fn remove(tx: &mut Tx<'_>, id: i64) -> DbResult<()> {
    let row = sqlx::query!(
        r#"SELECT url, official AS "official: bool" FROM marketplace WHERE id = ?"#,
        id
    )
    .fetch_optional(&mut *tx.tx)
    .await?
    .ok_or(DomainError::NotFound)?;
    if row.official {
        return Err(DomainError::Forbidden.into());
    }
    sqlx::query!("DELETE FROM marketplace WHERE id = ?", id)
        .execute(&mut *tx.tx)
        .await?;
    audit::record(
        tx,
        "marketplace.remove",
        "marketplace",
        id,
        Some(&json!({ "url": row.url })),
        None,
    )
    .await
}

/// Resultado de una descarga: nombre y descripción del catálogo, o el error.
pub async fn set_fetched(
    tx: &mut Tx<'_>,
    id: i64,
    name: Option<&str>,
    description: Option<&str>,
    error: Option<&str>,
) -> DbResult<()> {
    let now = tx.now;
    // Si falla, se queda el nombre de la última vez que fue bien.
    sqlx::query!(
        "UPDATE marketplace SET fetched_at = ?, fetch_error = ?,
             name = CASE WHEN ? IS NULL THEN ? ELSE name END,
             description = CASE WHEN ? IS NULL THEN ? ELSE description END
         WHERE id = ?",
        now,
        error,
        error,
        name,
        error,
        description,
        id
    )
    .execute(&mut *tx.tx)
    .await?;
    Ok(())
}
