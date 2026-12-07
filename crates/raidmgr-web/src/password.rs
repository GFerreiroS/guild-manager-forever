//! Contraseñas con argon2id (parámetros por defecto de la crate, los que recomienda OWASP).
//! El cálculo es costoso a propósito: va en un hilo de bloqueo.

use std::sync::LazyLock;

use argon2::Argon2;
use argon2::password_hash::phc::PasswordHash;
use argon2::password_hash::{PasswordHasher, PasswordVerifier};

use crate::error::{AppError, AppResult};

/// Hash de relleno: si el usuario no existe se verifica contra él, para que el tiempo de
/// respuesta no delate qué nombres existen.
static DUMMY: LazyLock<Option<String>> = LazyLock::new(|| {
    Argon2::default()
        .hash_password(b"raidmgr-dummy-password")
        .ok()
        .map(|h| h.to_string())
});

fn hash_sync(password: &str) -> AppResult<String> {
    Argon2::default()
        .hash_password(password.as_bytes())
        .map(|h| h.to_string())
        .map_err(|e| AppError::Internal(format!("argon2: {e}")))
}

fn verify_sync(stored: Option<&str>, password: &str) -> bool {
    let (phc, real) = match stored {
        Some(s) => (Some(s), true),
        None => (DUMMY.as_deref(), false),
    };
    let ok = phc
        .and_then(|p| PasswordHash::new(p).ok())
        .is_some_and(|h| {
            Argon2::default()
                .verify_password(password.as_bytes(), &h)
                .is_ok()
        });
    ok && real
}

pub async fn hash(password: String) -> AppResult<String> {
    tokio::task::spawn_blocking(move || hash_sync(&password))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))?
}

/// `stored = None` (usuario inexistente o sin contraseña) siempre da `false`, tardando lo mismo.
pub async fn verify(stored: Option<String>, password: String) -> AppResult<bool> {
    tokio::task::spawn_blocking(move || verify_sync(stored.as_deref(), &password))
        .await
        .map_err(|e| AppError::Internal(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_and_verify() {
        let h = hash_sync("correct horse battery").unwrap_or_default();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_sync(Some(&h), "correct horse battery"));
        assert!(!verify_sync(Some(&h), "wrong horse battery"));
        assert!(!verify_sync(None, "raidmgr-dummy-password"));
        assert!(!verify_sync(Some("no es un hash"), "x"));
    }
}
