//! Web Push sin dependencias nativas (sin OpenSSL):
//! - Autenticación del servidor con **VAPID** (RFC 8292): JWT ES256 en `Authorization: vapid t=…, k=…`.
//! - Cifrado del mensaje con **aes128gcm** (RFC 8188 + RFC 8291).
//!
//! Formato de claves (el mismo de la librería `web-push` de npm que usaba la v0.1):
//! - `vapid_private_key`: escalar P-256 de 32 bytes en base64url.
//! - `vapid_public_key`: punto P-256 sin comprimir (65 bytes) en base64url.

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hkdf::Hkdf;
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::sec1::ToSec1Point;
use p256::{PublicKey, SecretKey};
use sha2::Sha256;

/// Cliente HTTP exclusivo para enviar avisos Web Push: **no sigue redirecciones** (un
/// servicio de push permitido no puede redirigir la petición firmada a otro host) y tiene
/// tiempos de espera cortos.
pub fn push_client() -> &'static reqwest::Client {
    static CLIENT: std::sync::LazyLock<reqwest::Client> = std::sync::LazyLock::new(|| {
        reqwest::Client::builder()
            .user_agent(concat!("kimeku/", env!("CARGO_PKG_VERSION")))
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    });
    &CLIENT
}

/// Tamaño de registro declarado en la cabecera aes128gcm.
const RECORD_SIZE: u32 = 4096;
/// Máximo de texto plano que cabe en un único registro (rs - 16 de tag - 1 delimitador).
pub const MAX_PLAINTEXT: usize = RECORD_SIZE as usize - 17;

#[derive(Debug, thiserror::Error)]
pub enum WebPushError {
    #[error("clave VAPID no válida")]
    InvalidVapidKey,
    #[error("claves de la suscripción no válidas")]
    InvalidSubscriptionKeys,
    #[error("mensaje demasiado grande")]
    PayloadTooLarge,
    #[error("endpoint no válido")]
    InvalidEndpoint,
    #[error("error de cifrado")]
    Crypto,
}

fn b64d(s: &str) -> Option<Vec<u8>> {
    // Se aceptan variantes con relleno o con alfabeto estándar (algunos navegadores antiguos).
    let s = s.trim().trim_end_matches('=');
    URL_SAFE_NO_PAD.decode(s).ok().or_else(|| {
        base64::engine::general_purpose::STANDARD_NO_PAD
            .decode(s)
            .ok()
    })
}

/// Punto P-256 sin comprimir (65 bytes).
pub fn point_bytes(pk: &PublicKey) -> Vec<u8> {
    pk.to_sec1_point(false).as_bytes().to_vec()
}

pub fn b64e(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}

/// Valida la clave pública `p256dh` de una suscripción (punto P-256 sin comprimir).
pub fn parse_p256dh(s: &str) -> Result<PublicKey, WebPushError> {
    let bytes = b64d(s).ok_or(WebPushError::InvalidSubscriptionKeys)?;
    if bytes.len() != 65 || bytes[0] != 0x04 {
        return Err(WebPushError::InvalidSubscriptionKeys);
    }
    PublicKey::from_sec1_bytes(&bytes).map_err(|_| WebPushError::InvalidSubscriptionKeys)
}

/// Valida el secreto `auth` de una suscripción (16 bytes).
pub fn parse_auth(s: &str) -> Result<[u8; 16], WebPushError> {
    let bytes = b64d(s).ok_or(WebPushError::InvalidSubscriptionKeys)?;
    bytes
        .try_into()
        .map_err(|_| WebPushError::InvalidSubscriptionKeys)
}

/// Claves VAPID del servidor.
#[derive(Clone)]
pub struct VapidKeys {
    signing: SigningKey,
    /// Clave pública sin comprimir (65 bytes) en base64url.
    public_b64: String,
    subject: String,
}

impl std::fmt::Debug for VapidKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("VapidKeys")
            .field("public", &self.public_b64)
            .finish_non_exhaustive()
    }
}

impl VapidKeys {
    /// Carga las claves desde la configuración. `public` es opcional: si viene, debe
    /// corresponder a la privada.
    pub fn from_config(
        private_b64: &str,
        public_b64: Option<&str>,
        subject: Option<&str>,
    ) -> Result<Self, WebPushError> {
        let raw = b64d(private_b64).ok_or(WebPushError::InvalidVapidKey)?;
        let secret = SecretKey::from_slice(&raw).map_err(|_| WebPushError::InvalidVapidKey)?;
        let public = secret.public_key();
        let derived = b64e(&point_bytes(&public));
        if let Some(p) = public_b64
            && b64d(p).map(|b| b64e(&b)) != Some(derived.clone())
        {
            return Err(WebPushError::InvalidVapidKey);
        }
        let subject = subject
            .map(str::trim)
            .filter(|s| s.starts_with("mailto:") || s.starts_with("https://"))
            .unwrap_or("mailto:admin@kimeku.local")
            .to_string();
        Ok(Self {
            signing: SigningKey::from(secret),
            public_b64: derived,
            subject,
        })
    }

    pub fn public_key_b64(&self) -> &str {
        &self.public_b64
    }

    /// Cabecera `Authorization` VAPID para un endpoint (aud = origen del endpoint).
    pub fn authorization(
        &self,
        endpoint: &url::Url,
        now_unix: i64,
    ) -> Result<String, WebPushError> {
        let origin = endpoint.origin();
        if !origin.is_tuple() {
            return Err(WebPushError::InvalidEndpoint);
        }
        let aud = origin.ascii_serialization();
        let header = b64e(br#"{"typ":"JWT","alg":"ES256"}"#);
        let claims = serde_json::json!({
            "aud": aud,
            // Máximo permitido: 24 h. Se usa 12 h.
            "exp": now_unix + 12 * 3600,
            "sub": self.subject,
        });
        let claims = b64e(claims.to_string().as_bytes());
        let signing_input = format!("{header}.{claims}");
        let sig: Signature = self.signing.sign(signing_input.as_bytes());
        let jwt = format!("{signing_input}.{}", b64e(&sig.to_bytes()));
        Ok(format!("vapid t={jwt}, k={}", self.public_b64))
    }
}

/// Claves VAPID de la configuración: `None` si no están configuradas.
pub fn vapid_from_config(cfg: &kimeku_core::Config) -> Option<Result<VapidKeys, WebPushError>> {
    let private = cfg
        .vapid_private_key
        .as_deref()
        .filter(|s| !s.trim().is_empty())?;
    Some(VapidKeys::from_config(
        private,
        cfg.vapid_public_key
            .as_deref()
            .filter(|s| !s.trim().is_empty()),
        cfg.vapid_subject.as_deref(),
    ))
}

/// Cifra `plaintext` para una suscripción (aes128gcm, un único registro).
pub fn encrypt(
    plaintext: &[u8],
    ua_public: &PublicKey,
    auth_secret: &[u8; 16],
) -> Result<Vec<u8>, WebPushError> {
    let mut salt = [0u8; 16];
    kimeku_core::crypto::fill_random(&mut salt);
    let as_secret = loop {
        let mut raw = [0u8; 32];
        kimeku_core::crypto::fill_random(&mut raw);
        if let Ok(k) = SecretKey::from_slice(&raw) {
            break k;
        }
    };
    encrypt_with(plaintext, ua_public, auth_secret, &as_secret, &salt)
}

/// Igual que [`encrypt`] con la clave efímera y la sal dadas (vectores de prueba del RFC 8291).
pub fn encrypt_with(
    plaintext: &[u8],
    ua_public: &PublicKey,
    auth_secret: &[u8; 16],
    as_secret: &SecretKey,
    salt: &[u8; 16],
) -> Result<Vec<u8>, WebPushError> {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes128Gcm, Nonce};

    if plaintext.len() > MAX_PLAINTEXT {
        return Err(WebPushError::PayloadTooLarge);
    }
    let as_public = point_bytes(&as_secret.public_key());
    let ua_public_bytes = point_bytes(ua_public);
    let shared = as_secret.diffie_hellman(ua_public);

    // RFC 8291 §3.4: IKM = HKDF(auth_secret, ecdh_secret, "WebPush: info\0" || ua_public || as_public, 32)
    let mut key_info = Vec::with_capacity(14 + 65 + 65);
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(&ua_public_bytes);
    key_info.extend_from_slice(&as_public);
    let mut ikm = [0u8; 32];
    Hkdf::<Sha256>::new(Some(auth_secret), shared.raw_secret_bytes().as_slice())
        .expand(&key_info, &mut ikm)
        .map_err(|_| WebPushError::Crypto)?;

    // RFC 8188 §2.2/2.3
    let hk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0u8; 16];
    let mut nonce = [0u8; 12];
    hk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .map_err(|_| WebPushError::Crypto)?;
    hk.expand(b"Content-Encoding: nonce\0", &mut nonce)
        .map_err(|_| WebPushError::Crypto)?;

    let mut record = Vec::with_capacity(plaintext.len() + 1);
    record.extend_from_slice(plaintext);
    record.push(0x02); // delimitador de último registro, sin relleno
    let cipher = Aes128Gcm::new_from_slice(&cek).map_err(|_| WebPushError::Crypto)?;
    #[allow(deprecated)]
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce), record.as_slice())
        .map_err(|_| WebPushError::Crypto)?;

    let mut out = Vec::with_capacity(16 + 4 + 1 + 65 + ct.len());
    out.extend_from_slice(salt);
    out.extend_from_slice(&RECORD_SIZE.to_be_bytes());
    out.push(as_public.len() as u8);
    out.extend_from_slice(&as_public);
    out.extend_from_slice(&ct);
    Ok(out)
}

/// Descifra un mensaje aes128gcm como lo haría el navegador (para tests).
#[cfg(any(test, feature = "test-support"))]
pub fn decrypt(
    body: &[u8],
    ua_secret: &SecretKey,
    auth_secret: &[u8; 16],
) -> Result<Vec<u8>, WebPushError> {
    use aes_gcm::aead::{Aead, KeyInit};
    use aes_gcm::{Aes128Gcm, Nonce};

    if body.len() < 21 {
        return Err(WebPushError::Crypto);
    }
    let salt = &body[..16];
    let idlen = body[20] as usize;
    let keyid = body.get(21..21 + idlen).ok_or(WebPushError::Crypto)?;
    let ct = &body[21 + idlen..];
    let as_public = PublicKey::from_sec1_bytes(keyid).map_err(|_| WebPushError::Crypto)?;
    let ua_public = point_bytes(&ua_secret.public_key());
    let shared = ua_secret.diffie_hellman(&as_public);
    let mut key_info = Vec::new();
    key_info.extend_from_slice(b"WebPush: info\0");
    key_info.extend_from_slice(&ua_public);
    key_info.extend_from_slice(keyid);
    let mut ikm = [0u8; 32];
    Hkdf::<Sha256>::new(Some(auth_secret), shared.raw_secret_bytes().as_slice())
        .expand(&key_info, &mut ikm)
        .map_err(|_| WebPushError::Crypto)?;
    let hk = Hkdf::<Sha256>::new(Some(salt), &ikm);
    let mut cek = [0u8; 16];
    let mut nonce = [0u8; 12];
    hk.expand(b"Content-Encoding: aes128gcm\0", &mut cek)
        .map_err(|_| WebPushError::Crypto)?;
    hk.expand(b"Content-Encoding: nonce\0", &mut nonce)
        .map_err(|_| WebPushError::Crypto)?;
    let cipher = Aes128Gcm::new_from_slice(&cek).map_err(|_| WebPushError::Crypto)?;
    #[allow(deprecated)]
    let mut pt = cipher
        .decrypt(Nonce::from_slice(&nonce), ct)
        .map_err(|_| WebPushError::Crypto)?;
    // quitar relleno y delimitador
    while pt.last() == Some(&0) {
        pt.pop();
    }
    if pt.pop() != Some(0x02) {
        return Err(WebPushError::Crypto);
    }
    Ok(pt)
}

/// Hosts de servicios de push conocidos. El servidor solo envía a estos destinos
/// (evita usar las alarmas para hacer peticiones a la red interna: SSRF).
const PUSH_HOST_SUFFIXES: &[&str] = &[
    "fcm.googleapis.com",
    "android.googleapis.com",
    "push.services.mozilla.com",
    "notify.windows.com",
    "push.apple.com",
];

/// Valida el endpoint de una suscripción: https, sin credenciales, host de un servicio de push conocido.
pub fn validate_endpoint(endpoint: &str) -> Result<url::Url, WebPushError> {
    if endpoint.len() > 2048 {
        return Err(WebPushError::InvalidEndpoint);
    }
    let url = url::Url::parse(endpoint).map_err(|_| WebPushError::InvalidEndpoint)?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some_and(|p| p != 443)
    {
        return Err(WebPushError::InvalidEndpoint);
    }
    let Some(url::Host::Domain(host)) = url.host() else {
        return Err(WebPushError::InvalidEndpoint);
    };
    let host = host.to_ascii_lowercase();
    let ok = PUSH_HOST_SUFFIXES
        .iter()
        .any(|s| host == *s || host.ends_with(&format!(".{s}")));
    if !ok {
        return Err(WebPushError::InvalidEndpoint);
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    // RFC 8291 §5 (ejemplo completo).
    const PLAINTEXT: &str = "When I grow up, I want to be a watermelon";
    const AS_PRIVATE: &str = "yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw";
    const UA_PRIVATE: &str = "q1dXpw3UpT5VOmu_cf_v6ih07Aems3njxI-JWgLcM94";
    const UA_PUBLIC: &str =
        "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4";
    const AUTH: &str = "BTBZMqHH6r4Tts7J_aSIgg";
    const SALT: &str = "DGv6ra1nlYgDCS1FRnbzlw";
    const EXPECTED: &str = "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN";

    #[test]
    fn rfc8291_vector() {
        let as_secret = SecretKey::from_slice(&b64d(AS_PRIVATE).unwrap()).unwrap();
        let ua_public = parse_p256dh(UA_PUBLIC).unwrap();
        let auth = parse_auth(AUTH).unwrap();
        let salt: [u8; 16] = b64d(SALT).unwrap().try_into().unwrap();
        let out = encrypt_with(PLAINTEXT.as_bytes(), &ua_public, &auth, &as_secret, &salt).unwrap();
        assert_eq!(b64e(&out), EXPECTED);
        let ua_secret = SecretKey::from_slice(&b64d(UA_PRIVATE).unwrap()).unwrap();
        assert_eq!(
            decrypt(&out, &ua_secret, &auth).unwrap(),
            PLAINTEXT.as_bytes()
        );
    }

    #[test]
    fn random_roundtrip_and_vapid() {
        let ua_secret = SecretKey::from_slice(&[7u8; 32]).unwrap();
        let auth = [9u8; 16];
        let out = encrypt(b"{\"a\":1}", &ua_secret.public_key(), &auth).unwrap();
        assert_eq!(decrypt(&out, &ua_secret, &auth).unwrap(), b"{\"a\":1}");

        let vapid = VapidKeys::from_config(&b64e(&[3u8; 32]), None, None).unwrap();
        let url = url::Url::parse("https://fcm.googleapis.com/fcm/send/abc").unwrap();
        let h = vapid.authorization(&url, 1_700_000_000).unwrap();
        assert!(h.starts_with("vapid t="));
        assert!(h.ends_with(&format!(", k={}", vapid.public_key_b64())));
        // La clave pública dada debe corresponder a la privada.
        assert!(VapidKeys::from_config(&b64e(&[3u8; 32]), Some(UA_PUBLIC), None).is_err());
    }

    #[test]
    fn endpoint_allowlist() {
        assert!(validate_endpoint("https://fcm.googleapis.com/fcm/send/x").is_ok());
        assert!(validate_endpoint("https://updates.push.services.mozilla.com/wpush/v2/x").is_ok());
        assert!(validate_endpoint("https://web.push.apple.com/x").is_ok());
        assert!(validate_endpoint("http://fcm.googleapis.com/x").is_err());
        assert!(validate_endpoint("https://127.0.0.1/x").is_err());
        assert!(validate_endpoint("https://evil-fcm.googleapis.com.attacker.io/x").is_err());
        assert!(validate_endpoint("https://user:pw@fcm.googleapis.com/x").is_err());
        assert!(validate_endpoint("https://fcm.googleapis.com:8443/x").is_err());
    }
}
