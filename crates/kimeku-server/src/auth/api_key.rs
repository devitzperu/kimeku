//! API keys.
//!
//! Formato nuevo: `kmk_<8 hex>_<128 hex>` (secreto de 64 bytes = 512 bits).
//! En la BD: `prefix = "kmk_<8 hex>"` y `key_hash = sha256_hex(clave completa)`.
//! Un token de alta entropía no necesita un hash lento: SHA-256 basta y permite
//! verificar rápido. Se comparan los hashes en tiempo constante.
//!
//! Legado v0: `dia_<prefijo>_<secreto>` con bcrypt (`hash_algo = 'bcrypt'`).

use kimeku_authz::{Principal, Scope};
use kimeku_core::crypto::{ct_eq, fill_random, sha256_hex};

use super::load_principal;
use crate::AppError;

pub const NEW_PREFIX: &str = "kmk_";
const LEGACY_PREFIX: &str = "dia_";

pub fn looks_like_api_key(s: &str) -> bool {
    s.starts_with(NEW_PREFIX) || s.starts_with(LEGACY_PREFIX)
}

/// Clave recién generada: `plaintext` se muestra UNA vez; se guarda `prefix` + `hash`.
pub struct GeneratedKey {
    pub plaintext: String,
    pub prefix: String,
    pub hash: String,
}

pub fn generate() -> GeneratedKey {
    let mut p = [0u8; 4];
    fill_random(&mut p);
    let mut s = [0u8; 64];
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

/// `(id, org_id, user_id, hash_algo, key_hash, scopes)`
type KeyRow = (String, String, String, String, String, Vec<String>);

/// Longitud máxima aceptada de una clave (las nuevas miden 141; las de la v0, ~43).
const MAX_KEY_LEN: usize = 300;

/// Verifica una API key y devuelve el `Principal` con sus scopes.
///
/// - Solo claves no revocadas y no expiradas, de un usuario activo de la misma
///   organización que la clave y con rol interno (los `CLIENT` no usan la API).
/// - SHA-256 comparado en tiempo constante; las claves de la v0 (bcrypt) se verifican
///   una vez y se migran a SHA-256 para no pagar bcrypt en cada petición. bcrypt pasa
///   por el semáforo global de contraseñas (503 si está saturado).
pub async fn verify(pool: &sqlx::PgPool, key: &str) -> Result<Option<Principal>, AppError> {
    if key.len() > MAX_KEY_LEN || !key.is_ascii() {
        return Ok(None);
    }
    let row: Option<KeyRow> = if let Some(rest) = key.strip_prefix(NEW_PREFIX) {
        let Some((p, secret)) = rest.split_once('_') else {
            return Ok(None);
        };
        if p.len() != 8 || !p.bytes().all(|b| b.is_ascii_hexdigit()) || secret.is_empty() {
            return Ok(None);
        }
        let prefix = format!("{NEW_PREFIX}{p}");
        sqlx::query_as(
            "SELECT id, org_id, user_id, hash_algo, key_hash, scopes FROM api_keys
             WHERE prefix = $1 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())",
        )
        .bind(prefix)
        .fetch_optional(pool)
        .await?
    } else if key.starts_with(LEGACY_PREFIX) {
        // El prefijo de la v0 puede contener '_' (base64url): se busca por "empieza con".
        // Incluye las ya migradas a SHA-256 (conservan su prefijo `dia_`).
        sqlx::query_as(
            "SELECT id, org_id, user_id, hash_algo, key_hash, scopes FROM api_keys
             WHERE starts_with(prefix, 'dia_') AND starts_with($1, prefix || '_')
               AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())
             ORDER BY length(prefix) DESC LIMIT 1",
        )
        .bind(key)
        .fetch_optional(pool)
        .await?
    } else {
        None
    };
    let Some((id, key_org, user_id, algo, stored, scopes)) = row else {
        return Ok(None);
    };

    let computed = sha256_hex(key.as_bytes());
    let ok = match algo.as_str() {
        "sha256" => ct_eq(computed.as_bytes(), stored.as_bytes()),
        "bcrypt" => {
            let key = key.to_owned();
            let ok = kimeku_core::password::run_limited(move || {
                bcrypt::verify(key, &stored).unwrap_or(false)
            })
            .await?;
            if ok {
                // Migración transparente a SHA-256 (mismo texto de la clave).
                sqlx::query(
                    "UPDATE api_keys SET hash_algo = 'sha256', key_hash = $2
                     WHERE id = $1 AND hash_algo = 'bcrypt'",
                )
                .bind(&id)
                .bind(&computed)
                .execute(pool)
                .await?;
            }
            ok
        }
        _ => false,
    };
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
    }
}
