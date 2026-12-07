//! Límite de intentos fallidos de login por nombre de usuario (en memoria).
//!
//! Frena la fuerza bruta contra una cuenta. Se pierde al reiniciar, lo cual es aceptable: el
//! coste de argon2 ya limita el ritmo, y esto evita miles de intentos seguidos.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const MAX_FAILURES: u32 = 10;
pub const WINDOW: Duration = Duration::from_mins(15);

#[derive(Debug, Default)]
pub struct LoginLimiter {
    failures: Mutex<HashMap<String, (u32, Instant)>>,
}

impl LoginLimiter {
    /// ¿Se puede intentar con esta clave ahora?
    pub fn allowed(&self, key: &str) -> bool {
        let Ok(mut m) = self.failures.lock() else {
            return true;
        };
        let now = Instant::now();
        m.retain(|_, (_, since)| now.duration_since(*since) < WINDOW);
        m.get(key).is_none_or(|(n, _)| *n < MAX_FAILURES)
    }

    pub fn failed(&self, key: &str) {
        if let Ok(mut m) = self.failures.lock() {
            let e = m.entry(key.to_owned()).or_insert((0, Instant::now()));
            e.0 += 1;
        }
    }

    pub fn succeeded(&self, key: &str) {
        if let Ok(mut m) = self.failures.lock() {
            m.remove(key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_after_max_failures() {
        let l = LoginLimiter::default();
        for _ in 0..MAX_FAILURES {
            assert!(l.allowed("gabi"));
            l.failed("gabi");
        }
        assert!(!l.allowed("gabi"));
        assert!(l.allowed("otro"));
        l.succeeded("gabi");
        assert!(l.allowed("gabi"));
    }
}
