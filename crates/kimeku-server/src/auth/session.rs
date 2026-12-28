//! Sesiones en base de datos. La cookie lleva un token aleatorio de 32 bytes;
//! en la BD se guarda HMAC-SHA256(clave_de_sesión, token): una copia de la BD no
//! permite fabricar cookies. Rotar la clave: la nueva firma, las anteriores verifican
//! durante el periodo de gracia (llavero `KIMEKU_SESSION_KEYS`).

use axum_extra::extract::cookie::{Cookie, SameSite};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hmac::{Hmac, KeyInit, Mac};
use kimeku_authz::Principal;
use sha2::Sha256;

use super::{SESSION_COOKIE, SessionInfo, load_principal};
use crate::AppState;

type HmacSha256 = Hmac<Sha256>;

pub fn hash_token(secret: &str, token: &str) -> Vec<u8> {
    let mut mac =
        HmacSha256::new_from_slice(secret.as_bytes()).expect("HMAC acepta cualquier longitud");
    mac.update(token.as_bytes());
    mac.finalize().into_bytes().to_vec()
}

fn random_token() -> String {
    let mut b = [0u8; 32];
    kimeku_core::crypto::fill_random(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

/// Crea una sesión y devuelve `(token_para_cookie, csrf_token)`.
pub async fn create(
    state: &AppState,
    user_id: &str,
    user_agent: Option<&str>,
    ip: Option<std::net::IpAddr>,
) -> sqlx::Result<(String, String)> {
    let token = random_token();
    let csrf = random_token();
    let (_, active) = state
        .session_keys
        .first()
        .expect("llavero de sesiones no vacío");
    let ttl = state.config.session_ttl_hours;
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, csrf_token, user_agent, ip, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(hours => $6::int))",
    )
    .bind(user_id)
    .bind(hash_token(active, &token))
    .bind(&csrf)
    .bind(user_agent.map(|s| s.chars().take(300).collect::<String>()))
    .bind(ip.map(sqlx::types::ipnet::IpNet::from))
    .bind(ttl as i32)
    .execute(&state.pool)
    .await?;
    Ok((token, csrf))
}

/// Busca una sesión válida por token (probando todas las claves del llavero).
pub async fn lookup(
    state: &AppState,
    token: &str,
) -> sqlx::Result<Option<(Principal, SessionInfo)>> {
    if token.len() > 128 {
        return Ok(None);
    }
    let hashes: Vec<Vec<u8>> = state
        .session_keys
        .iter()
        .map(|(_, k)| hash_token(k, token))
        .collect();
    let row: Option<(String, String, String)> = sqlx::query_as(
        "UPDATE sessions SET last_seen_at = now()
         WHERE token_hash = ANY($1) AND revoked_at IS NULL AND expires_at > now()
         RETURNING id, user_id, csrf_token",
    )
    .bind(&hashes)
    .fetch_optional(&state.pool)
    .await?;
    let Some((session_id, user_id, csrf_token)) = row else {
        return Ok(None);
    };
    let Some(p) = load_principal(&state.pool, &user_id, None, None).await? else {
        return Ok(None);
    };
    Ok(Some((
        p,
        SessionInfo {
            session_id,
            csrf_token,
        },
    )))
}

pub async fn revoke(state: &AppState, session_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id = $1")
        .bind(session_id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

pub async fn revoke_all_for_user(state: &AppState, user_id: &str) -> sqlx::Result<()> {
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL")
        .bind(user_id)
        .execute(&state.pool)
        .await?;
    Ok(())
}

/// Cookie de sesión con atributos seguros.
pub fn cookie(state: &AppState, token: String) -> Cookie<'static> {
    let mut c = Cookie::new(SESSION_COOKIE, token);
    c.set_http_only(true);
    c.set_same_site(SameSite::Lax);
    c.set_path("/");
    c.set_secure(state.config.is_https());
    c.set_max_age(Some(cookie::time::Duration::hours(
        state.config.session_ttl_hours,
    )));
    c
}

/// Cookie que borra la sesión en el navegador.
pub fn removal_cookie(state: &AppState) -> Cookie<'static> {
    let mut c = Cookie::new(SESSION_COOKIE, "");
    c.set_http_only(true);
    c.set_same_site(SameSite::Lax);
    c.set_path("/");
    c.set_secure(state.config.is_https());
    c.make_removal();
    c
}
