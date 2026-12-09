//! Tipos y reglas puras del Raid Manager.
//!
//! Este crate no hace IO ni es asíncrono: solo responde preguntas como
//! "¿puede este pj entrar en este roster?" o "¿tiene lockout?". Las mismas
//! reglas se garantizan además en la base de datos (ver `migrations/`).

pub mod account;
pub mod attendance;
pub mod character;
pub mod error;
pub mod lineup;
pub mod lockout;
pub mod permissions;
pub mod roster;
pub mod schedule;
pub mod signup;
pub mod types;

pub use error::{DomainError, DomainResult};
pub use types::*;

/// Instante en milisegundos Unix (UTC). Es como se guarda todo en la base de datos.
pub type Millis = i64;

/// Idiomas soportados por la interfaz (los del cliente europeo de `WoW`).
pub const LOCALES: [&str; 7] = ["es", "en", "de", "fr", "it", "pt", "ru"];

/// Longitud máxima del comentario de un sign-up.
pub const MAX_SIGNUP_COMMENT: usize = 500;
