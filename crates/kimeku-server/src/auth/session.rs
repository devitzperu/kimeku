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

use super::{SessionInfo, load_principal, session_cookie_name};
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
    // Acotado: una configuración absurda no debe desbordar el entero de la consulta.
    let ttl = state.config.session_ttl_hours.clamp(1, 24 * 366);
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, csrf_token, user_agent, ip, expires_at)
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(hours => $6::int))",
    )
    .bind(user_id)
    .bind(hash_token(active, &token))
    .bind(&csrf)
    .bind(user_agent.map(|s| s.chars().take(300).collect::<String>()))
    .bind(ip.map(sqlx::types::ipnet::IpNet::from))
    .bind(i32::try_from(ttl).unwrap_or(24))
    .execute(&state.pool)
    .await?;
    Ok((token, csrf))
}

/// Longitud máxima de un token de sesión aceptado (los generados miden 43).
const MAX_TOKEN_LEN: usize = 128;

/// Busca una sesión válida por token (probando todas las claves del llavero).
///
/// Solo sesiones no revocadas, no expiradas, de usuarios activos y que no sean cuentas
/// de servicio. `last_seen_at` se actualiza como mucho cada 5 minutos (evita una
/// escritura por petición).
pub async fn lookup(
    state: &AppState,
    token: &str,
) -> sqlx::Result<Option<(Principal, SessionInfo)>> {
    if token.is_empty() || token.len() > MAX_TOKEN_LEN {
        return Ok(None);
    }
    let hashes: Vec<Vec<u8>> = state
        .session_keys
        .iter()
        .map(|(_, k)| hash_token(k, token))
        .collect();
    let row: Option<(String, String, String)> = sqlx::query_as(
        "WITH s AS (
           SELECT s.id, s.user_id, s.csrf_token, s.last_seen_at
           FROM sessions s JOIN users u ON u.id = s.user_id
           WHERE s.token_hash = ANY($1) AND s.revoked_at IS NULL AND s.expires_at > now()
             AND u.disabled_at IS NULL AND NOT u.is_service
           LIMIT 1
         ), touch AS (
           UPDATE sessions SET last_seen_at = now()
           WHERE id IN (SELECT id FROM s WHERE last_seen_at < now() - interval '5 minutes')
         )
         SELECT id, user_id, csrf_token FROM s",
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

/// Revoca todas las sesiones del usuario salvo `keep_session_id` (p. ej. tras cambiar la
/// contraseña). Usar dentro de la transacción del cambio.
pub async fn revoke_others(
    conn: &mut sqlx::PgConnection,
    user_id: &str,
    keep_session_id: Option<&str>,
) -> sqlx::Result<u64> {
    let r = sqlx::query(
        "UPDATE sessions SET revoked_at = now()
         WHERE user_id = $1 AND revoked_at IS NULL AND ($2::text IS NULL OR id <> $2)",
    )
    .bind(user_id)
    .bind(keep_session_id)
    .execute(conn)
    .await?;
    Ok(r.rows_affected())
}

/// Cookie de sesión con atributos seguros. Con https: `__Host-kimeku_session`, `Secure`,
/// `Path=/` y sin `Domain` (requisitos del prefijo `__Host-`).
pub fn cookie(state: &AppState, token: String) -> Cookie<'static> {
    let mut c = Cookie::new(session_cookie_name(&state.config), token);
    c.set_http_only(true);
    c.set_same_site(SameSite::Lax);
    c.set_path("/");
    c.set_secure(state.config.is_https());
    c.set_max_age(Some(cookie::time::Duration::hours(
        state.config.session_ttl_hours.clamp(1, 24 * 366),
    )));
    c
}

/// Cookie que borra la sesión en el navegador.
pub fn removal_cookie(state: &AppState) -> Cookie<'static> {
    let mut c = Cookie::new(session_cookie_name(&state.config), "");
    c.set_http_only(true);
    c.set_same_site(SameSite::Lax);
    c.set_path("/");
    c.set_secure(state.config.is_https());
    c.make_removal();
    c
}
