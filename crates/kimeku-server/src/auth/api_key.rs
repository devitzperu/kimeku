//! API keys.
//!
//! Formato nuevo: `kmk_<8 hex>_<128 hex>` (secreto de 64 bytes = 512 bits).
//! En la BD: `prefix = "kmk_<8 hex>"` y `key_hash = sha256_hex(clave completa)`.
//! Un token de alta entropía no necesita un hash lento: SHA-256 basta y permite
//! verificar rápido. Se comparan los hashes en tiempo constante.
//! Cualquier otro formato (p. ej. las claves `dia_` de la v0.1) se rechaza sin consultar la BD.

use kimeku_authz::{Principal, Scope};
use kimeku_core::crypto::{ct_eq, fill_random, sha256_hex};

use super::load_principal;
use crate::AppError;

pub const NEW_PREFIX: &str = "kmk_";
/// Hex del identificador público (`kmk_<8 hex>`).
const PREFIX_HEX_LEN: usize = 8;
/// Hex del secreto (64 bytes).
const SECRET_HEX_LEN: usize = 128;

pub fn looks_like_api_key(s: &str) -> bool {
    s.starts_with(NEW_PREFIX)
}

/// Prefijo público (`kmk_<8 hex>`) si `key` tiene exactamente el formato de una clave.
fn parse_prefix(key: &str) -> Option<&str> {
    let rest = key.strip_prefix(NEW_PREFIX)?;
    let (p, secret) = rest.split_once('_')?;
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    (hex(p, PREFIX_HEX_LEN) && hex(secret, SECRET_HEX_LEN))
        .then(|| &key[..NEW_PREFIX.len() + PREFIX_HEX_LEN])
}

/// Clave recién generada: `plaintext` se muestra UNA vez; se guarda `prefix` + `hash`.
pub struct GeneratedKey {
    pub plaintext: String,
    pub prefix: String,
    pub hash: String,
}

pub fn generate() -> GeneratedKey {
    let mut p = [0u8; PREFIX_HEX_LEN / 2];
    fill_random(&mut p);
    let mut s = [0u8; SECRET_HEX_LEN / 2];
    fill_random(&mut s);
    let prefix = format!("{NEW_PREFIX}{}", hex::encode(p));
    let plaintext = format!("{prefix}_{}", hex::encode(s));
    let hash = sha256_hex(plaintext.as_bytes());
    GeneratedKey {
        plaintext,
        prefix,
        hash,
    }
}

/// `(id, org_id, user_id, key_hash, scopes)`
type KeyRow = (String, String, String, String, Vec<String>);

/// Verifica una API key y devuelve el `Principal` con sus scopes.
///
/// - Solo claves con el formato exacto `kmk_<8 hex>_<128 hex>`, no revocadas y no
///   expiradas, de un usuario activo de la misma organización que la clave y con rol
///   interno (los `CLIENT` no usan la API).
/// - SHA-256 comparado en tiempo constante.
pub async fn verify(pool: &sqlx::PgPool, key: &str) -> Result<Option<Principal>, AppError> {
    let Some(prefix) = parse_prefix(key) else {
        return Ok(None);
    };
    let row: Option<KeyRow> = sqlx::query_as(
        "SELECT id, org_id, user_id, key_hash, scopes FROM api_keys
         WHERE prefix = $1 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())",
    )
    .bind(prefix)
    .fetch_optional(pool)
    .await?;
    let Some((id, key_org, user_id, stored, scopes)) = row else {
        return Ok(None);
    };

    let ok = ct_eq(sha256_hex(key.as_bytes()).as_bytes(), stored.as_bytes());
    if !ok {
        return Ok(None);
    }
    let scopes: Vec<Scope> = scopes.iter().filter_map(|s| Scope::parse(s)).collect();
    let Some(principal) = load_principal(pool, &user_id, Some(scopes), Some(id.clone())).await?
    else {
        return Ok(None);
    };
    // Los usuarios CLIENT no usan la API pública; la clave y el usuario deben ser de la misma organización.
    if !principal.role.is_internal() || principal.org_id != key_org {
        return Ok(None);
    }
    // `last_used_at` con resolución de un minuto: evita una escritura por petición.
    sqlx::query(
        "UPDATE api_keys SET last_used_at = now()
         WHERE id = $1 AND (last_used_at IS NULL OR last_used_at < now() - interval '1 minute')",
    )
    .bind(&id)
    .execute(pool)
    .await?;
    Ok(Some(principal))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_key_format() {
        let k = generate();
        assert!(looks_like_api_key(&k.plaintext));
        assert_eq!(k.prefix.len(), NEW_PREFIX.len() + 8);
        assert_eq!(k.plaintext.len(), k.prefix.len() + 1 + 128);
        assert!(k.plaintext.starts_with(&format!("{}_", k.prefix)));
        assert_eq!(k.hash, sha256_hex(k.plaintext.as_bytes()));
        assert_ne!(generate().plaintext, k.plaintext);
        assert_eq!(parse_prefix(&k.plaintext), Some(k.prefix.as_str()));
    }

    #[test]
    fn only_the_exact_format_is_accepted() {
        let secret = "a".repeat(SECRET_HEX_LEN);
        assert_eq!(
            parse_prefix(&format!("kmk_0123abcd_{secret}")),
            Some("kmk_0123abcd")
        );
        for bad in [
            "dia_a_B-9x_otro-secreto".to_string(),
            format!("dia_0123abcd_{secret}"),
            "kmk_00000000_abcd".to_string(),
            format!("kmk_0123abc_{secret}"),
            format!("kmk_0123abcz_{secret}"),
            format!("kmk_0123abcd_{secret}0"),
            format!("kmk_0123abcd-{secret}"),
            String::new(),
        ] {
            assert_eq!(parse_prefix(&bad), None, "{bad}");
        }
    }
}
