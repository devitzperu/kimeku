//! Limitador de intentos en memoria (login, registro, cambio de contraseña).
//!
//! **Por instancia**: el estado vive en la memoria del proceso. Con varias instancias
//! detrás de un balanceador, cada una cuenta por separado (el límite efectivo se
//! multiplica por el número de instancias). Es una defensa contra fuerza bruta, no un
//! control exacto.
//!
//! Política: se cuentan los intentos de una clave (p. ej. `IP + email`). [`Limiter::check`]
//! **reserva** el intento de forma atómica antes de verificar nada (cuenta como fallo
//! hasta que se demuestre lo contrario) y [`Limiter::record_success`] lo borra si
//! resultó correcto: N peticiones en paralelo no consiguen N intentos «gratis». A partir
//! de `threshold` intentos, la clave queda bloqueada
//! `base_lockout · 2^(intentos − threshold)`, con un máximo de `max_lockout` (backoff
//! exponencial). Los intentos se olvidan tras `window` sin intentos nuevos.
//!
//! IPs: las claves usan [`ip_bucket`] (IPv6 agrupada por /64, porque un solo cliente
//! suele disponer de un /64 entero). La IP sale de [`super::ClientIp`]: detrás de un
//! proxy inverso hay que declararlo en `trusted_proxies`; si no, todos los clientes
//! comparten la IP del proxy (y su límite).

use std::collections::HashMap;
use std::net::IpAddr;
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

    /// Reserva un intento: `Err(retry_after)` si la clave está bloqueada (el intento
    /// rechazado no cuenta); si no, lo cuenta como fallo de forma atómica y devuelve `Ok`.
    /// Tras verificar, llama a [`Self::record_success`] si fue correcto.
    pub fn check(&self, key: &str) -> Result<(), Duration> {
        let now = Instant::now();
        let mut map = self.lock();
        if let Some(until) = map.get(key).and_then(|e| e.locked_until)
            && until > now
        {
            return Err(until - now);
        }
        if let Some(lock) = self.count(&mut map, key, now) {
            tracing::warn!(
                lock_secs = lock.as_secs(),
                "límite de intentos alcanzado: bloqueo temporal"
            );
        }
        Ok(())
    }

    /// ¿Está bloqueada la clave? No cuenta intento.
    pub fn peek(&self, key: &str) -> Result<(), Duration> {
        let now = Instant::now();
        match self.lock().get(key).and_then(|e| e.locked_until) {
            Some(until) if until > now => Err(until - now),
            _ => Ok(()),
        }
    }

    /// Registra un fallo adicional (sin reserva previa). Devuelve el bloqueo aplicado.
    pub fn record_failure(&self, key: &str) -> Option<Duration> {
        let now = Instant::now();
        let mut map = self.lock();
        self.count(&mut map, key, now)
    }

    fn count(&self, map: &mut HashMap<String, Entry>, key: &str, now: Instant) -> Option<Duration> {
        let p = self.policy;
        if map.len() >= p.max_entries && !map.contains_key(key) {
            Self::prune(map, now, p);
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

/// Clave de una IP para los limitadores: IPv4 completa; IPv6 agrupada por /64
/// (las IPv4 mapeadas en IPv6 se tratan como IPv4). `-` si no se conoce.
pub fn ip_bucket(ip: Option<IpAddr>) -> String {
    match ip.map(|i| i.to_canonical()) {
        None => "-".into(),
        Some(IpAddr::V4(v4)) => v4.to_string(),
        Some(IpAddr::V6(v6)) => {
            let s = v6.segments();
            format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
        }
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

/// Login por cuenta (independiente de la IP): 20 fallos en 15 min, luego 30 s, 1 min…
/// hasta 15 min. Rotar IPs no da intentos ilimitados contra una cuenta. Contrapartida
/// conocida: un atacante puede retrasar el login de una cuenta concreta (bloqueos cortos).
pub static LOGIN_ACCOUNT: LazyLock<Limiter> = LazyLock::new(|| {
    Limiter::new(Policy {
        threshold: 20,
        base_lockout: Duration::from_secs(30),
        max_lockout: Duration::from_secs(15 * 60),
        window: Duration::from_secs(15 * 60),
        max_entries: 100_000,
    })
});

/// Invitaciones (consultar y aceptar): cada petición cuenta; 30 por IP cada 15 min.
pub static INVITATION: LazyLock<Limiter> = LazyLock::new(|| {
    Limiter::new(Policy {
        threshold: 30,
        base_lockout: Duration::from_secs(5 * 60),
        max_lockout: Duration::from_secs(60 * 60),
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
        assert!(l.peek("k").is_ok());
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
    fn check_reserves_attempts() {
        let l = Limiter::new(policy());
        // 3 reservas sin resultado (verificación en curso): la 4.ª ya se rechaza.
        assert!(l.check("k").is_ok());
        assert!(l.check("k").is_ok());
        assert!(l.check("k").is_ok());
        assert!(l.check("k").is_err());
        assert!(l.peek("k").is_err());
        l.record_success("k");
        assert!(l.check("k").is_ok());
    }

    #[test]
    fn parallel_checks_get_at_most_threshold() {
        let l = std::sync::Arc::new(Limiter::new(policy()));
        let ok: usize = (0..32)
            .map(|_| {
                let l = l.clone();
                std::thread::spawn(move || l.check("k").is_ok() as usize)
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().unwrap())
            .sum();
        assert_eq!(ok, 3);
    }

    #[test]
    fn ipv6_bucketed_by_64() {
        let a: IpAddr = "2001:db8:1:2:aaaa::1".parse().unwrap();
        let b: IpAddr = "2001:db8:1:2:ffff:1:2:3".parse().unwrap();
        let c: IpAddr = "2001:db8:1:3::1".parse().unwrap();
        assert_eq!(ip_bucket(Some(a)), ip_bucket(Some(b)));
        assert_ne!(ip_bucket(Some(a)), ip_bucket(Some(c)));
        assert_eq!(ip_bucket(Some(a)), "2001:db8:1:2::/64");
        let v4: IpAddr = "::ffff:10.0.0.1".parse().unwrap();
        assert_eq!(ip_bucket(Some(v4)), "10.0.0.1");
        assert_eq!(ip_bucket(None), "-");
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
