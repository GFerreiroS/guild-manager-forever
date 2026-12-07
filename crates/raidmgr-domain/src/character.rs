//! Identidad de los personajes de Forever: nombre + apellido, únicos por región.

use crate::{DomainError, DomainResult};

/// Longitud máxima de un nombre o apellido (con margen sobre lo que permite el juego).
pub const MAX_NAME_LEN: usize = 24;

/// Normaliza un nombre o apellido: sin espacios a los lados, no vacío, sin espacios ni guiones dentro.
pub fn normalize_name(field: &'static str, raw: &str) -> DomainResult<String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err(DomainError::Required(field));
    }
    if name.chars().count() > MAX_NAME_LEN {
        return Err(DomainError::TooLong {
            field,
            max: MAX_NAME_LEN,
        });
    }
    if !name.chars().all(char::is_alphabetic) {
        return Err(DomainError::InvalidValue {
            field,
            value: name.to_owned(),
        });
    }
    // Primera letra en mayúscula y el resto en minúscula, como en el juego.
    let mut chars = name.chars();
    let first: String = chars
        .next()
        .map_or_else(String::new, |c| c.to_uppercase().collect());
    Ok(first + &chars.as_str().to_lowercase())
}

/// Clave de búsqueda `nombre-apellido` en minúsculas (la misma que usa la API de Forever).
pub fn lookup_key(name: &str, surname: &str) -> String {
    format!(
        "{}-{}",
        name.trim().to_lowercase(),
        surname.trim().to_lowercase()
    )
}

/// Nombre para mostrar.
pub fn display_name(name: &str, surname: &str) -> String {
    format!("{name} {surname}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_key_is_lowercase_with_hyphen() {
        assert_eq!(lookup_key("Ada", "Brightwood"), "ada-brightwood");
        assert_eq!(lookup_key(" ÁDA ", "Brightwood"), "áda-brightwood");
    }

    #[test]
    fn normalize_rejects_bad_names() {
        assert_eq!(
            normalize_name("name", "  ").err(),
            Some(DomainError::Required("name"))
        );
        assert!(normalize_name("name", "Ada Lovelace").is_err());
        assert!(normalize_name("name", "Ada-1").is_err());
        assert!(normalize_name("name", &"a".repeat(30)).is_err());
        assert_eq!(normalize_name("name", "aDA").ok().as_deref(), Some("Ada"));
        assert_eq!(
            normalize_name("name", "élodie").ok().as_deref(),
            Some("Élodie")
        );
    }
}
