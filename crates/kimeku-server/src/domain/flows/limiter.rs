//! Limitadores en memoria (por instancia) para endpoints de flows y webhooks entrantes:
//! ventana fija por clave y conjunto de ids vistos con caducidad (deduplicación).
//!
//! Con el mapa lleno se descartan primero las ventanas caducadas y, si sigue lleno, la
//! entrada más antigua (nunca se vacía entero: eso reiniciaría el límite de todos).

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
struct Window {
    start: Instant,
    count: u32,
}

/// Límite de `limit` eventos por `window` y clave.
pub struct WindowLimiter {
    limit: u32,
    window: Duration,
    max_keys: usize,
    map: Mutex<HashMap<String, Window>>,
}

/// Longitud máxima de una clave (las más largas se recortan).
const MAX_KEY_LEN: usize = 200;

impl WindowLimiter {
    pub fn new(limit: u32, window: Duration, max_keys: usize) -> Self {
        Self {
            limit,
            window,
            max_keys: max_keys.max(1),
            map: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Window>> {
        self.map.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Cuenta un evento; `false` si se superó el límite de la ventana.
    pub fn hit(&self, key: &str) -> bool {
        let key: String = key.chars().take(MAX_KEY_LEN).collect();
        let now = Instant::now();
        let mut map = self.lock();
        if map.len() >= self.max_keys && !map.contains_key(&key) {
            let window = self.window;
            map.retain(|_, w| now.duration_since(w.start) < window);
            if map.len() >= self.max_keys
                && let Some(oldest) = map
                    .iter()
                    .min_by_key(|(_, w)| w.start)
                    .map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
        }
        let w = map.entry(key).or_insert(Window {
            start: now,
            count: 0,
        });
        if now.duration_since(w.start) >= self.window {
            *w = Window {
                start: now,
                count: 0,
            };
        }
        w.count = w.count.saturating_add(1);
        w.count <= self.limit
    }

    /// Número de claves en memoria (tests).
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Vacía el limitador (tests).
    pub fn clear(&self) {
        self.lock().clear();
    }
}

/// Conjunto de ids vistos recientemente (p. ej. `X-GitHub-Delivery`).
pub struct SeenSet {
    ttl: Duration,
    max_keys: usize,
    map: Mutex<HashMap<String, Instant>>,
}

impl SeenSet {
    pub fn new(ttl: Duration, max_keys: usize) -> Self {
        Self {
            ttl,
            max_keys: max_keys.max(1),
            map: Mutex::new(HashMap::new()),
        }
    }

    /// Registra `id`; `false` si ya se había visto dentro del TTL.
    pub fn first_time(&self, id: &str) -> bool {
        let id: String = id.chars().take(MAX_KEY_LEN).collect();
        let now = Instant::now();
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(seen) = map.get(&id)
            && now.duration_since(*seen) < self.ttl
        {
            return false;
        }
        if map.len() >= self.max_keys && !map.contains_key(&id) {
            let ttl = self.ttl;
            map.retain(|_, t| now.duration_since(*t) < ttl);
            if map.len() >= self.max_keys
                && let Some(oldest) = map.iter().min_by_key(|(_, t)| **t).map(|(k, _)| k.clone())
            {
                map.remove(&oldest);
            }
        }
        map.insert(id, now);
        true
    }

    /// Olvida un id (si el trabajo no llegó a encolarse).
    pub fn forget(&self, id: &str) {
        let id: String = id.chars().take(MAX_KEY_LEN).collect();
        self.map
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }

    pub fn clear(&self) {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }
}

/// `true` si `s` tiene la forma de un UUID en texto (36 caracteres).
pub fn looks_like_uuid(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 36
        && b.iter().enumerate().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => *c == b'-',
            _ => c.is_ascii_hexdigit(),
        })
}

/// `true` si `s` tiene la forma de un id de Kimeku: UUID (filas nuevas) o cuid (filas
/// migradas desde la v0: minúsculas y dígitos, 20 a 32 caracteres).
pub fn looks_like_id(s: &str) -> bool {
    looks_like_uuid(s)
        || ((20..=32).contains(&s.len())
            && s.bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_limits_and_evicts_only_old_keys() {
        let l = WindowLimiter::new(2, Duration::from_secs(60), 3);
        assert!(l.hit("a"));
        assert!(l.hit("a"));
        assert!(!l.hit("a"));
        assert!(l.hit("b"));
        assert!(l.hit("c"));
        // Lleno: entra "d" descartando solo la más antigua ("a"), no todo el mapa.
        assert!(l.hit("d"));
        assert_eq!(l.len(), 3);
        assert!(l.hit("b"));
        assert!(!l.hit("b"), "el contador de b se conserva");
    }

    #[test]
    fn window_resets_after_expiry() {
        let l = WindowLimiter::new(1, Duration::from_millis(30), 10);
        assert!(l.hit("k"));
        assert!(!l.hit("k"));
        std::thread::sleep(Duration::from_millis(40));
        assert!(l.hit("k"));
    }

    #[test]
    fn seen_set_dedupes() {
        let s = SeenSet::new(Duration::from_secs(60), 2);
        assert!(s.first_time("x"));
        assert!(!s.first_time("x"));
        s.forget("x");
        assert!(s.first_time("x"));
        assert!(s.first_time("y"));
        assert!(s.first_time("z"));
        assert!(!s.first_time("z"));
    }

    #[test]
    fn uuid_shape() {
        assert!(looks_like_uuid("019b1c2e-7a3f-7c00-8000-0123456789ab"));
        assert!(!looks_like_uuid("019b1c2e7a3f7c0080000123456789ab"));
        assert!(!looks_like_uuid("../../etc/passwd"));
        assert!(!looks_like_uuid(""));
        assert!(looks_like_id("clx2abcde0000qwertyuiop12"));
        assert!(!looks_like_id("Robert'); DROP TABLE"));
    }
}
