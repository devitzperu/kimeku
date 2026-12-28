//! Tokens de invitación: 32 bytes aleatorios en base64url. En la BD solo se guarda su
//! SHA-256 (`invitations.token_hash`); el texto se muestra una sola vez al crearla.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// Longitud de un token generado (32 bytes en base64url sin relleno).
pub const TOKEN_LEN: usize = 43;

/// Validez por defecto y máxima de una invitación.
pub const DEFAULT_TTL_HOURS: i64 = 72;
pub const MAX_TTL_HOURS: i64 = 24 * 30;

pub fn new_token() -> String {
    let mut b = [0u8; 32];
    kimeku_core::crypto::fill_random(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

pub fn hash_token(token: &str) -> Vec<u8> {
    kimeku_core::crypto::sha256(token.as_bytes()).to_vec()
}

/// Formato plausible (evita consultas con basura).
pub fn is_well_formed(token: &str) -> bool {
    token.len() == TOKEN_LEN
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// URL que se entrega al invitado: `{public_url}/invite/{token}`.
pub fn url(public_url: &str, token: &str) -> String {
    format!("{}/invite/{token}", public_url.trim_end_matches('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_roundtrip() {
        let t = new_token();
        assert!(is_well_formed(&t));
        assert_eq!(hash_token(&t).len(), 32);
        assert!(!is_well_formed("corto"));
        assert_eq!(
            url("https://k.example/", "abc"),
            "https://k.example/invite/abc"
        );
    }
}
