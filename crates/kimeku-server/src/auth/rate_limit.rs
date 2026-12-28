//! Limitador de intentos en memoria (login, registro, cambio de contraseña).
//!
//! **Por instancia**: el estado vive en la memoria del proceso. Con varias instancias
//! detrás de un balanceador, cada una cuenta por separado (el límite efectivo se
//! multiplica por el número de instancias). Es una defensa contra fuerza bruta, no un
//! control exacto.
//!
//! Política: se cuentan los fallos de una clave (p. ej. `IP + email`). A partir de
//! `threshold` fallos, la clave queda bloqueada `base_lockout · 2^(fallos − threshold)`,
//! con un máximo de `max_lockout` (backoff exponencial). Los fallos se olvidan tras
//! `window` sin fallos nuevos, y un acierto borra la clave.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
pub struct Policy {
    pub threshold: u32,
    pub base_lockout: Duration,
    pub max_lockout: Duration,
    pub window: Duration,
    /// Máximo de claves en memoria (las más viejas se purgan al superarlo).
    pub max_entries: usize,
}

#[derive(Debug, Clone, Copy)]
struct Entry {
    failures: u32,
    last_failure: Instant,
    locked_until: Option<Instant>,
}

pub struct Limiter {
    policy: Policy,
    entries: Mutex<HashMap<String, Entry>>,
}

impl Limiter {
    pub fn new(policy: Policy) -> Self {
        Self {
            policy,
            entries: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Entry>> {
        // Un pánico con el lock tomado no debe desactivar el limitador.
        self.entries.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `Err(retry_after)` si la clave está bloqueada.
    pub fn check(&self, key: &str) -> Result<(), Duration> {
        let now = Instant::now();
        let map = self.lock();
        match map.get(key).and_then(|e| e.locked_until) {
            Some(until) if until > now => Err(until - now),
            _ => Ok(()),
        }
    }

    /// Registra un fallo. Devuelve el bloqueo aplicado, si lo hay.
    pub fn record_failure(&self, key: &str) -> Option<Duration> {
        let now = Instant::now();
        let p = self.policy;
        let mut map = self.lock();
        if map.len() >= p.max_entries && !map.contains_key(key) {
            Self::prune(&mut map, now, p);
            if map.len() >= p.max_entries {
                // Sigue lleno: se descarta la entrada más antigua.
                if let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, e)| e.last_failure)
                    .map(|(k, _)| k.clone())
                {
                    map.remove(&oldest);
                }
            }
        }
        let e = map.entry(key.to_owned()).or_insert(Entry {
            failures: 0,
            last_failure: now,
            locked_until: None,
        });
        if now.duration_since(e.last_failure) > p.window {
            e.failures = 0;
            e.locked_until = None;
        }
        e.failures = e.failures.saturating_add(1);
        e.last_failure = now;
        if e.failures >= p.threshold {
            let exp = (e.failures - p.threshold).min(16);
            let lock = p
                .base_lockout
                .saturating_mul(1u32 << exp)
                .min(p.max_lockout);
            e.locked_until = Some(now + lock);
            Some(lock)
        } else {
            None
        }
    }

    /// Acierto: olvida los fallos de la clave.
    pub fn record_success(&self, key: &str) {
        self.lock().remove(key);
    }

    fn prune(map: &mut HashMap<String, Entry>, now: Instant, p: Policy) {
        map.retain(|_, e| {
            let locked = e.locked_until.is_some_and(|u| u > now);
            locked || now.duration_since(e.last_failure) <= p.window
        });
    }
}

/// Login: 5 fallos por `IP + email`, luego 30 s, 1 min, 2 min… hasta 15 min.
pub static LOGIN: LazyLock<Limiter> = LazyLock::new(|| {
    Limiter::new(Policy {
        threshold: 5,
        base_lockout: Duration::from_secs(30),
        max_lockout: Duration::from_secs(15 * 60),
        window: Duration::from_secs(15 * 60),
        max_entries: 100_000,
    })
});

/// Cambio de contraseña: 5 fallos de la contraseña actual por usuario.
pub static PASSWORD_CHANGE: LazyLock<Limiter> = LazyLock::new(|| {
    Limiter::new(Policy {
        threshold: 5,
        base_lockout: Duration::from_secs(60),
        max_lockout: Duration::from_secs(30 * 60),
        window: Duration::from_secs(30 * 60),
        max_entries: 100_000,
    })
});

/// Registro abierto: cada intento cuenta; 10 por IP y hora.
pub static REGISTER: LazyLock<Limiter> = LazyLock::new(|| {
    Limiter::new(Policy {
        threshold: 10,
        base_lockout: Duration::from_secs(10 * 60),
        max_lockout: Duration::from_secs(60 * 60),
        window: Duration::from_secs(60 * 60),
        max_entries: 100_000,
    })
});

#[cfg(test)]
mod tests {
    use super::*;

    fn policy() -> Policy {
        Policy {
            threshold: 3,
            base_lockout: Duration::from_secs(10),
            max_lockout: Duration::from_secs(25),
            window: Duration::from_secs(60),
            max_entries: 4,
        }
    }

    #[test]
    fn locks_after_threshold_with_backoff() {
        let l = Limiter::new(policy());
        assert!(l.check("k").is_ok());
        assert_eq!(l.record_failure("k"), None);
        assert_eq!(l.record_failure("k"), None);
        assert_eq!(l.record_failure("k"), Some(Duration::from_secs(10)));
        assert!(l.check("k").is_err());
        assert_eq!(l.record_failure("k"), Some(Duration::from_secs(20)));
        // tope
        assert_eq!(l.record_failure("k"), Some(Duration::from_secs(25)));
        assert!(l.check("otra").is_ok());
        l.record_success("k");
        assert!(l.check("k").is_ok());
    }

    #[test]
    fn bounded_memory() {
        let l = Limiter::new(policy());
        for i in 0..20 {
            l.record_failure(&format!("k{i}"));
        }
        assert!(l.lock().len() <= 4);
    }
}
