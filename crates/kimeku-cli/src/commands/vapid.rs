//! `kimeku vapid generate`: par de claves VAPID (P-256) para notificaciones push.
//!
//! Formato (el que esperan web-push y los navegadores):
//! - pública: punto P-256 sin comprimir (65 bytes) en base64url sin relleno.
//! - privada: escalar de 32 bytes en base64url sin relleno.

use anyhow::bail;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use kimeku_core::secrets_file::{self, SecretsFile};
use p256::elliptic_curve::sec1::ToSec1Point;
use zeroize::Zeroizing;

use super::{Ctx, env_set, ui};
use crate::cli::VapidCommand;

pub struct VapidKeys {
    pub public_b64: String,
    pub private_b64: Zeroizing<String>,
}

pub fn generate_keys() -> VapidKeys {
    loop {
        let mut raw = Zeroizing::new([0u8; 32]);
        kimeku_core::crypto::fill_random(&mut *raw);
        // Probabilidad despreciable de que no sea un escalar válido; se reintenta.
        let Ok(sk) = p256::SecretKey::from_slice(&*raw) else {
            continue;
        };
        let point = sk.public_key().as_affine().to_sec1_point(false);
        return VapidKeys {
            public_b64: URL_SAFE_NO_PAD.encode(point.as_bytes()),
            private_b64: Zeroizing::new(URL_SAFE_NO_PAD.encode(*raw)),
        };
    }
}

fn validate_subject(s: &str) -> anyhow::Result<()> {
    let ok = match s.strip_prefix("mailto:") {
        Some(addr) => super::validate_email(addr).is_ok(),
        None => url::Url::parse(s).is_ok_and(|u| u.scheme() == "https"),
    };
    if !ok {
        bail!("subject inválido '{s}': usa mailto:admin@tuempresa.com o una URL https://");
    }
    Ok(())
}

pub fn run(ctx: &Ctx, cmd: VapidCommand) -> anyhow::Result<()> {
    let VapidCommand::Generate { force, subject } = cmd;
    let cfg = ctx.load_config()?;
    for k in [
        "KIMEKU_VAPID_PUBLIC_KEY",
        "KIMEKU_VAPID_PRIVATE_KEY",
        "KIMEKU_VAPID_SUBJECT",
    ] {
        if env_set(k) {
            bail!(
                "{k} está definida en el entorno y tiene prioridad sobre secrets.env: cámbiala donde se define"
            );
        }
    }
    let path = ctx.secrets_path();
    let mut file = SecretsFile::load(&path)?;
    let exists =
        file.contains("KIMEKU_VAPID_PUBLIC_KEY") || file.contains("KIMEKU_VAPID_PRIVATE_KEY");
    if exists && !force {
        bail!(
            "ya hay claves VAPID. Reemplazarlas invalida las suscripciones push actuales \
             (los usuarios deberán volver a aceptar las notificaciones). Usa --force para continuar"
        );
    }
    let subject = match subject {
        Some(s) => s,
        None => match file.get("KIMEKU_VAPID_SUBJECT").filter(|s| !s.is_empty()) {
            Some(s) => s,
            None if cfg.is_https() => cfg.public_url.clone(),
            None => {
                bail!("indica --subject mailto:admin@tuempresa.com (la URL pública no es https)")
            }
        },
    };
    validate_subject(&subject)?;

    let keys = generate_keys();
    file.set("KIMEKU_VAPID_PUBLIC_KEY", &keys.public_b64)?;
    file.set("KIMEKU_VAPID_PRIVATE_KEY", &keys.private_b64)?;
    file.set("KIMEKU_VAPID_SUBJECT", &subject)?;
    if let Some(b) = secrets_file::backup(&path)? {
        ui::info(format!("copia de seguridad: {}", b.display()));
    }
    file.write_atomic(&path)?;
    if ctx.json {
        return ui::print_json(&serde_json::json!({
            "publicKey": keys.public_b64,
            "subject": subject,
        }));
    }
    ui::ok("claves VAPID generadas y guardadas en secrets.env");
    ui::info(format!("pública: {}", keys.public_b64));
    ui::info(format!("contacto: {subject}"));
    if exists {
        ui::warn(
            "las suscripciones push anteriores dejarán de funcionar: los usuarios deberán volver a activarlas",
        );
    }
    ui::info("Reinicia el servidor para aplicarlas (sudo systemctl restart kimeku)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_web_push_compatible() {
        let k = generate_keys();
        let public = URL_SAFE_NO_PAD.decode(&k.public_b64).unwrap();
        assert_eq!(public.len(), 65);
        assert_eq!(public[0], 0x04);
        assert_eq!(
            URL_SAFE_NO_PAD
                .decode(k.private_b64.as_bytes())
                .unwrap()
                .len(),
            32
        );
        // El Web Push propio del servidor acepta el par generado (la pública debe corresponder).
        let v = kimeku_server::domain::todos::webpush::VapidKeys::from_config(
            &k.private_b64,
            Some(&k.public_b64),
            Some("mailto:admin@example.com"),
        )
        .unwrap();
        assert_eq!(v.public_key_b64(), k.public_b64);
    }

    #[test]
    fn subjects() {
        assert!(validate_subject("mailto:admin@example.com").is_ok());
        assert!(validate_subject("https://kimeku.example.com").is_ok());
        assert!(validate_subject("http://x.com").is_err());
        assert!(validate_subject("mailto:nope").is_err());
    }
}
