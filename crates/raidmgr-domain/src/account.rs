//! Cuentas del core: nombre de usuario y contraseña (D-71 revisada).
//!
//! El core no depende de ningún servicio externo para entrar. Los logins externos
//! (Battle.net, Discord…) los aportan plugins con la capacidad `identity` y se vinculan a una
//! cuenta de aquí.

use crate::{DomainError, DomainResult};

pub const USERNAME_MIN: usize = 3;
pub const USERNAME_MAX: usize = 32;
pub const PASSWORD_MIN: usize = 10;
pub const PASSWORD_MAX: usize = 128;

fn allowed(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | '#')
}

/// Clave de unicidad: el nombre en minúsculas ("Gabriel" y "gabriel" son el mismo usuario).
pub fn username_key(username: &str) -> String {
    username.trim().to_lowercase()
}

/// Nombre de usuario: 3-32 caracteres; letras, cifras y `_ - . #` (cabe un `BattleTag`).
pub fn validate_username(username: &str) -> DomainResult<()> {
    let n = username.chars().count();
    if !(USERNAME_MIN..=USERNAME_MAX).contains(&n) || !username.chars().all(allowed) {
        return Err(DomainError::BadUsername);
    }
    Ok(())
}

/// Contraseña: 10-128 caracteres. Sin reglas de composición (NIST 800-63B).
pub fn validate_password(password: &str) -> DomainResult<()> {
    let n = password.chars().count();
    if n < PASSWORD_MIN {
        return Err(DomainError::WeakPassword { min: PASSWORD_MIN });
    }
    if n > PASSWORD_MAX {
        return Err(DomainError::TooLong {
            field: "password",
            max: PASSWORD_MAX,
        });
    }
    Ok(())
}

/// Nombre base para una cuenta creada desde un login externo (p. ej. el `BattleTag`).
/// Si queda vacío o corto, `usuario`. El llamador añade un sufijo si ya existe.
pub fn username_from_display(display: &str) -> String {
    let s: String = display
        .chars()
        .filter(|c| allowed(*c))
        .take(USERNAME_MAX - 4)
        .collect();
    if s.chars().count() < USERNAME_MIN {
        "usuario".to_owned()
    } else {
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames() {
        for ok in ["gabi", "Gabriel#1234", "raid.lead_2", "Ñandú"] {
            assert!(validate_username(ok).is_ok(), "{ok}");
        }
        for bad in ["ab", "con espacio", "a/b", "<script>", &"x".repeat(33)] {
            assert_eq!(
                validate_username(bad),
                Err(DomainError::BadUsername),
                "{bad}"
            );
        }
        assert_eq!(username_key(" Gabriel "), "gabriel");
    }

    #[test]
    fn passwords() {
        assert!(validate_password("correcthorse").is_ok());
        assert_eq!(
            validate_password("corta"),
            Err(DomainError::WeakPassword { min: PASSWORD_MIN })
        );
        assert!(validate_password(&"x".repeat(129)).is_err());
    }

    #[test]
    fn from_display() {
        assert_eq!(username_from_display("Thrall#2345"), "Thrall#2345");
        assert_eq!(username_from_display("a b"), "usuario");
        assert!(validate_username(&username_from_display(&"y".repeat(80))).is_ok());
    }
}
