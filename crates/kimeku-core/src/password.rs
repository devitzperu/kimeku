//! Contraseñas: Argon2id (único formato aceptado).
//!
//! Calcular o verificar un hash cuesta ~20 MiB de memoria y decenas de milisegundos de
//! CPU. En el servidor **todo** cálculo (login, registro, invitaciones, cambio de
//! contraseña) pasa por [`run_limited`] / [`hash_password_async`] /
//! [`verify_password_async`]: un semáforo global limita los cálculos simultáneos al número
//! de CPUs (mínimo 2). Si no hay hueco en [`ACQUIRE_TIMEOUT`] se devuelve
//! [`PasswordError::Busy`] (el servidor responde 503 con `Retry-After`) en lugar de
//! encolar trabajo sin límite.

use std::sync::{Arc, LazyLock};
use std::time::Duration;

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use tokio::sync::Semaphore;

#[derive(Debug, thiserror::Error)]
pub enum PasswordError {
    #[error("no se pudo calcular el hash de la contraseña")]
    Hash,
    /// Demasiados cálculos de hash en curso: reintentar más tarde.
    #[error("servidor ocupado calculando contraseñas")]
    Busy,
    #[error("la tarea de hash terminó de forma inesperada")]
    Join,
}

/// Espera máxima por un hueco del semáforo antes de responder «ocupado».
pub const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(2);

static PERMITS: LazyLock<Arc<Semaphore>> =
    LazyLock::new(|| Arc::new(Semaphore::new(max_concurrent_hashes())));

/// Cálculos de hash simultáneos permitidos: CPUs disponibles, mínimo 2.
pub fn max_concurrent_hashes() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(2)
        .max(2)
}

/// Semáforo global (expuesto para tests y métricas).
pub fn hash_semaphore() -> &'static Arc<Semaphore> {
    &PERMITS
}

/// Ejecuta `f` (trabajo de CPU: hash/verificación) en el pool bloqueante de tokio,
/// limitado por el semáforo global. El permiso se mueve al hilo bloqueante: aunque el
/// cliente se desconecte (y se cancele el futuro) el hueco sigue ocupado hasta que el
/// cálculo termina, así que nunca hay más de N cálculos reales en paralelo.
pub async fn run_limited<T, F>(f: F) -> Result<T, PasswordError>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let permit = tokio::time::timeout(ACQUIRE_TIMEOUT, PERMITS.clone().acquire_owned())
        .await
        .map_err(|_| PasswordError::Busy)?
        .map_err(|_| PasswordError::Busy)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        f()
    })
    .await
    .map_err(|_| PasswordError::Join)
}

/// [`hash_password`] limitado por el semáforo global.
pub async fn hash_password_async(plain: String) -> Result<String, PasswordError> {
    run_limited(move || hash_password(&plain)).await?
}

/// [`verify_password`] limitado por el semáforo global.
pub async fn verify_password_async(plain: String, stored: String) -> Result<bool, PasswordError> {
    run_limited(move || verify_password(&plain, &stored)).await
}

/// Longitud mínima aceptada para contraseñas de usuarios.
pub const MIN_PASSWORD_LEN: usize = 10;

pub fn hash_password(plain: &str) -> Result<String, PasswordError> {
    let mut salt = [0u8; 16];
    crate::crypto::fill_random(&mut salt);
    let hash: PasswordHash = Argon2::default()
        .hash_password_with_salt(plain.as_bytes(), &salt)
        .map_err(|_| PasswordError::Hash)?;
    Ok(hash.to_string())
}

/// `true` si `plain` corresponde al hash Argon2 `stored`. Cualquier otro formato
/// (p. ej. bcrypt) se rechaza.
pub fn verify_password(plain: &str, stored: &str) -> bool {
    PasswordHash::new(stored).is_ok_and(|parsed| {
        Argon2::default()
            .verify_password(plain.as_bytes(), &parsed)
            .is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2_roundtrip() {
        let h = hash_password("una-clave-larga").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("una-clave-larga", &h));
        assert!(!verify_password("otra", &h));
    }

    #[tokio::test]
    async fn limited_returns_busy_when_saturated() {
        let n = max_concurrent_hashes();
        assert!(n >= 2);
        let all = hash_semaphore()
            .clone()
            .acquire_many_owned(n as u32)
            .await
            .unwrap();
        let t = std::time::Instant::now();
        let r = verify_password_async("x".into(), "y".into()).await;
        assert!(matches!(r, Err(PasswordError::Busy)), "{r:?}");
        assert!(t.elapsed() >= ACQUIRE_TIMEOUT);
        drop(all);
        let h = hash_password_async("una-clave-larga".into()).await.unwrap();
        assert!(
            verify_password_async("una-clave-larga".into(), h)
                .await
                .unwrap()
        );
    }

    #[test]
    fn non_argon2_hashes_are_rejected() {
        // Un hash con formato bcrypt no se acepta: solo Argon2.
        let bcrypt = "$2a$04$LC.7doBPyKRLihf9mIVZluHY5cxWXhf/cib3hX41ao5KnyuCyZ0Za";
        assert!(!verify_password("legado123", bcrypt));
        assert!(!verify_password("x", "texto-plano"));
        assert!(!verify_password("", ""));
    }
}
