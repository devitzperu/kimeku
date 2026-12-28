//! Contraseñas: Argon2id para hashes nuevos; bcrypt solo para verificar hashes de la v0.

use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};

#[derive(Debug, thiserror::Error)]
pub enum PasswordError {
    #[error("no se pudo calcular el hash de la contraseña")]
    Hash,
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

/// Resultado de verificar una contraseña.
#[derive(Debug, PartialEq, Eq)]
pub enum Verification {
    /// Correcta y el hash ya es Argon2id.
    Ok,
    /// Correcta pero el hash es de la v0 (bcrypt): conviene rehacerlo con Argon2id.
    OkNeedsRehash,
    Invalid,
}

pub fn verify_password(plain: &str, stored: &str) -> Verification {
    if stored.starts_with("$2a$") || stored.starts_with("$2b$") || stored.starts_with("$2y$") {
        return match bcrypt::verify(plain, stored) {
            Ok(true) => Verification::OkNeedsRehash,
            _ => Verification::Invalid,
        };
    }
    match PasswordHash::new(stored) {
        Ok(parsed)
            if Argon2::default()
                .verify_password(plain.as_bytes(), &parsed)
                .is_ok() =>
        {
            Verification::Ok
        }
        _ => Verification::Invalid,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argon2_roundtrip() {
        let h = hash_password("una-clave-larga").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert_eq!(verify_password("una-clave-larga", &h), Verification::Ok);
        assert_eq!(verify_password("otra", &h), Verification::Invalid);
    }

    #[test]
    fn bcrypt_legacy() {
        let h = bcrypt::hash("legado123", 4).unwrap();
        assert_eq!(
            verify_password("legado123", &h),
            Verification::OkNeedsRehash
        );
        assert_eq!(verify_password("x", &h), Verification::Invalid);
    }
}
