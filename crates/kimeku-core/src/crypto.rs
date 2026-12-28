//! Criptografía compartida.
//!
//! - Secretos aleatorios del CSPRNG del sistema (p. ej. 64 bytes → 128 caracteres hex).
//! - SHA-256 para tokens de alta entropía (sesiones, API keys, tokens de webhooks).
//! - Comparación en tiempo constante.
//! - Cifrado AES-256-GCM con **llavero versionado**: `enc:v2:<kid>:<base64url(nonce||ciphertext)>`.
//!   Se puede rotar la clave sin perder datos: las claves viejas siguen descifrando
//!   hasta que `kimeku secrets reencrypt` recifra todo con la clave activa.
//! - Lectura del formato de la v0 (`enc:v1:...`) para migrar tokens existentes.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

pub fn fill_random(buf: &mut [u8]) {
    rand::fill(buf);
}

/// Formato de salida de un secreto generado.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretFormat {
    Hex,
    Base64Url,
}

/// Genera un secreto de `length` caracteres. Con `Hex` y 128 caracteres: 64 bytes = 512 bits.
pub fn generate_secret(length: usize, format: SecretFormat) -> String {
    match format {
        SecretFormat::Hex => {
            let mut bytes = Zeroizing::new(vec![0u8; length.div_ceil(2)]);
            fill_random(&mut bytes);
            let mut s = hex::encode(&*bytes);
            s.truncate(length);
            s
        }
        SecretFormat::Base64Url => {
            let mut bytes = Zeroizing::new(vec![0u8; (length * 3).div_ceil(4)]);
            fill_random(&mut bytes);
            let mut s = URL_SAFE_NO_PAD.encode(&*bytes);
            s.truncate(length);
            s
        }
    }
}

/// Bits de entropía de un secreto generado con [`generate_secret`].
pub fn entropy_bits(length: usize, format: SecretFormat) -> usize {
    match format {
        SecretFormat::Hex => length * 4,
        SecretFormat::Base64Url => length * 6,
    }
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex::encode(sha256(data))
}

/// Compara en tiempo constante (para tokens, firmas, hashes).
pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && bool::from(a.ct_eq(b))
}

#[derive(Debug, thiserror::Error)]
pub enum CryptoError {
    #[error("clave de cifrado inválida: {0}")]
    InvalidKey(String),
    #[error("no hay clave de cifrado activa configurada")]
    NoActiveKey,
    #[error("clave '{0}' no encontrada en el llavero")]
    UnknownKey(String),
    #[error("formato cifrado inválido")]
    Format,
    #[error("no se pudo descifrar (clave incorrecta o datos alterados)")]
    Decrypt,
}

/// Una clave AES-256 con su identificador.
#[derive(Clone)]
pub struct EncryptionKey {
    pub kid: String,
    key: Zeroizing<[u8; 32]>,
}

impl std::fmt::Debug for EncryptionKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EncryptionKey")
            .field("kid", &self.kid)
            .finish_non_exhaustive()
    }
}

impl EncryptionKey {
    /// `kid` corto (letras, números, `-`), `key_b64`: 32 bytes en base64 estándar o url-safe.
    pub fn new(kid: &str, key_b64: &str) -> Result<Self, CryptoError> {
        if kid.is_empty() || !kid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(CryptoError::InvalidKey(format!("kid inválido: '{kid}'")));
        }
        let raw = STANDARD
            .decode(key_b64.trim())
            .or_else(|_| URL_SAFE_NO_PAD.decode(key_b64.trim()))
            .map_err(|_| CryptoError::InvalidKey("no es base64".into()))?;
        let arr: [u8; 32] = raw.try_into().map_err(|v: Vec<u8>| {
            CryptoError::InvalidKey(format!("debe tener 32 bytes (tiene {})", v.len()))
        })?;
        Ok(Self {
            kid: kid.to_string(),
            key: Zeroizing::new(arr),
        })
    }

    /// Genera una clave nueva (32 bytes aleatorios) en base64 estándar.
    pub fn generate_b64() -> String {
        let mut k = Zeroizing::new([0u8; 32]);
        fill_random(&mut *k);
        STANDARD.encode(k.as_slice())
    }

    fn cipher(&self) -> Aes256Gcm {
        Aes256Gcm::new_from_slice(&*self.key).expect("32 bytes")
    }
}

/// Llavero: la primera clave es la activa (cifra); todas descifran.
#[derive(Clone, Debug, Default)]
pub struct Keyring {
    keys: Vec<EncryptionKey>,
    /// Clave de la v0 (`INTEGRATIONS_ENCRYPTION_KEY`) para leer `enc:v1:`.
    legacy_v1: Option<EncryptionKey>,
}

const PREFIX_V2: &str = "enc:v2:";
const PREFIX_V1: &str = "enc:v1:";

impl Keyring {
    pub fn new(keys: Vec<EncryptionKey>) -> Self {
        Self {
            keys,
            legacy_v1: None,
        }
    }

    pub fn with_legacy_v1(mut self, key: Option<EncryptionKey>) -> Self {
        self.legacy_v1 = key;
        self
    }

    pub fn active_kid(&self) -> Option<&str> {
        self.keys.first().map(|k| k.kid.as_str())
    }

    pub fn is_encrypted(value: &str) -> bool {
        value.starts_with(PREFIX_V2) || value.starts_with(PREFIX_V1)
    }

    pub fn encrypt(&self, plaintext: &str) -> Result<String, CryptoError> {
        let key = self.keys.first().ok_or(CryptoError::NoActiveKey)?;
        let mut nonce = [0u8; 12];
        fill_random(&mut nonce);
        let ct = key
            .cipher()
            .encrypt(&Nonce::from(nonce), plaintext.as_bytes())
            .map_err(|_| CryptoError::Decrypt)?;
        let mut blob = Vec::with_capacity(12 + ct.len());
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ct);
        Ok(format!(
            "{PREFIX_V2}{}:{}",
            key.kid,
            URL_SAFE_NO_PAD.encode(blob)
        ))
    }

    pub fn decrypt(&self, value: &str) -> Result<Zeroizing<String>, CryptoError> {
        if let Some(rest) = value.strip_prefix(PREFIX_V2) {
            let (kid, b64) = rest.split_once(':').ok_or(CryptoError::Format)?;
            let key = self
                .keys
                .iter()
                .find(|k| k.kid == kid)
                .ok_or_else(|| CryptoError::UnknownKey(kid.to_string()))?;
            let blob = URL_SAFE_NO_PAD
                .decode(b64)
                .map_err(|_| CryptoError::Format)?;
            if blob.len() < 12 + 16 {
                return Err(CryptoError::Format);
            }
            let (nonce, ct) = blob.split_at(12);
            let pt = key
                .cipher()
                .decrypt(
                    &Nonce::try_from(nonce).map_err(|_| CryptoError::Decrypt)?,
                    ct,
                )
                .map_err(|_| CryptoError::Decrypt)?;
            return String::from_utf8(pt)
                .map(Zeroizing::new)
                .map_err(|_| CryptoError::Format);
        }
        if value.starts_with(PREFIX_V1) {
            return self.decrypt_v1(value);
        }
        Err(CryptoError::Format)
    }

    /// Formato v0: `enc:v1:<iv_b64>:<base64(ciphertext || tag)>` (base64 estándar, IV de 12 bytes).
    fn decrypt_v1(&self, value: &str) -> Result<Zeroizing<String>, CryptoError> {
        let key = self
            .legacy_v1
            .as_ref()
            .ok_or_else(|| CryptoError::UnknownKey("v1".into()))?;
        let rest = value.strip_prefix(PREFIX_V1).ok_or(CryptoError::Format)?;
        let (iv_b64, payload_b64) = rest.split_once(':').ok_or(CryptoError::Format)?;
        let iv = STANDARD.decode(iv_b64).map_err(|_| CryptoError::Format)?;
        let payload = STANDARD
            .decode(payload_b64)
            .map_err(|_| CryptoError::Format)?;
        if iv.len() != 12 || payload.len() < 17 {
            return Err(CryptoError::Format);
        }
        let pt = key
            .cipher()
            .decrypt(
                &Nonce::try_from(&iv[..]).map_err(|_| CryptoError::Decrypt)?,
                payload.as_ref(),
            )
            .map_err(|_| CryptoError::Decrypt)?;
        String::from_utf8(pt)
            .map(Zeroizing::new)
            .map_err(|_| CryptoError::Format)
    }

    /// ¿El valor está cifrado con una clave que no es la activa? (candidato a recifrar)
    pub fn needs_reencrypt(&self, value: &str) -> bool {
        match (value.strip_prefix(PREFIX_V2), self.active_kid()) {
            (Some(rest), Some(active)) => rest
                .split_once(':')
                .map(|(k, _)| k != active)
                .unwrap_or(false),
            _ => value.starts_with(PREFIX_V1),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secret_128_hex_is_512_bits() {
        let s = generate_secret(128, SecretFormat::Hex);
        assert_eq!(s.len(), 128);
        assert!(s.chars().all(|c| c.is_ascii_hexdigit()));
        assert_eq!(entropy_bits(128, SecretFormat::Hex), 512);
        assert_ne!(s, generate_secret(128, SecretFormat::Hex));
    }

    #[test]
    fn keyring_roundtrip_and_rotation() {
        let k1 = EncryptionKey::new("k1", &EncryptionKey::generate_b64()).unwrap();
        let k2 = EncryptionKey::new("k2", &EncryptionKey::generate_b64()).unwrap();
        let old = Keyring::new(vec![k1.clone()]);
        let enc = old.encrypt("token-secreto").unwrap();
        assert!(enc.starts_with("enc:v2:k1:"));
        // rotación: k2 activa, k1 sigue descifrando
        let rotated = Keyring::new(vec![k2, k1]);
        assert_eq!(&*rotated.decrypt(&enc).unwrap(), "token-secreto");
        assert!(rotated.needs_reencrypt(&enc));
        let re = rotated.encrypt("token-secreto").unwrap();
        assert!(!rotated.needs_reencrypt(&re));
    }

    #[test]
    fn tampered_ciphertext_fails() {
        let k = EncryptionKey::new("k", &EncryptionKey::generate_b64()).unwrap();
        let ring = Keyring::new(vec![k]);
        let mut enc = ring.encrypt("x").unwrap();
        let last = enc.pop().unwrap();
        enc.push(if last == 'A' { 'B' } else { 'A' });
        assert!(ring.decrypt(&enc).is_err());
    }

    #[test]
    fn ct_eq_works() {
        assert!(ct_eq(b"abc", b"abc"));
        assert!(!ct_eq(b"abc", b"abd"));
        assert!(!ct_eq(b"abc", b"abcd"));
    }
}
