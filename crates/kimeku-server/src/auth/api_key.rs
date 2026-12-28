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

type KeyRow = (String, String, String, String, Vec<String>);

/// Verifica una API key y devuelve el `Principal` con sus scopes.
pub async fn verify(pool: &sqlx::PgPool, key: &str) -> sqlx::Result<Option<Principal>> {
    if key.len() > 300 {
        return Ok(None);
    }
    let row: Option<KeyRow> = if let Some(rest) = key.strip_prefix(NEW_PREFIX) {
        let Some((p, _)) = rest.split_once('_') else {
            return Ok(None);
        };
        let prefix = format!("{NEW_PREFIX}{p}");
        sqlx::query_as(
            "SELECT id, user_id, hash_algo, key_hash, scopes FROM api_keys
             WHERE prefix = $1 AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())",
        )
        .bind(prefix)
        .fetch_optional(pool)
        .await?
    } else if key.starts_with(LEGACY_PREFIX) {
        // El prefijo de la v0 puede contener '_' (base64url): se busca por "empieza con".
        sqlx::query_as(
            "SELECT id, user_id, hash_algo, key_hash, scopes FROM api_keys
             WHERE hash_algo = 'bcrypt' AND starts_with($1, prefix || '_')
               AND revoked_at IS NULL AND (expires_at IS NULL OR expires_at > now())
             ORDER BY length(prefix) DESC LIMIT 1",
        )
        .bind(key)
        .fetch_optional(pool)
        .await?
    } else {
        None
    };
    let Some((id, user_id, algo, stored, scopes)) = row else {
        return Ok(None);
    };

    let ok = match algo.as_str() {
        "sha256" => ct_eq(sha256_hex(key.as_bytes()).as_bytes(), stored.as_bytes()),
        "bcrypt" => {
            let key = key.to_owned();
            tokio::task::spawn_blocking(move || bcrypt::verify(key, &stored).unwrap_or(false))
                .await
                .unwrap_or(false)
        }
        _ => false,
    };
    if !ok {
        return Ok(None);
    }
    let scopes: Vec<Scope> = scopes.iter().filter_map(|s| Scope::parse(s)).collect();
    let principal = load_principal(pool, &user_id, Some(scopes), Some(id.clone())).await?;
    if principal.is_some() {
        sqlx::query("UPDATE api_keys SET last_used_at = now() WHERE id = $1")
            .bind(&id)
            .execute(pool)
            .await?;
    }
    // Los usuarios CLIENT no usan la API pública.
    Ok(principal.filter(|p| p.role.is_internal()))
}
