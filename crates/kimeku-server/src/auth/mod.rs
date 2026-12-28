//! Autenticación (quién eres). La autorización (qué puedes hacer) es `kimeku_authz::can`.
//!
//! Dos vías:
//! - **Sesión de navegador**: cookie `kimeku_session` (HttpOnly, SameSite=Lax). Con
//!   `public_url` https se llama `__Host-kimeku_session` (Secure, `Path=/`, sin `Domain`):
//!   el prefijo impide que un subdominio o una conexión http la fije o la sobrescriba.
//!   Toda petición que modifica datos (POST/PUT/PATCH/DELETE) exige la cabecera
//!   `X-CSRF-Token` con el token de la sesión.
//! - **API key**: cabecera `X-API-Key: kmk_<prefijo>_<secreto>` (o `Authorization: Bearer kmk_...`).
//!   Las API keys no usan cookies, así que no necesitan CSRF; están limitadas por scopes.

pub mod api_key;
pub mod invitation;
pub mod rate_limit;
pub mod session;

use std::net::{IpAddr, SocketAddr};

use axum::extract::ConnectInfo;

use axum::extract::{FromRef, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method};
use kimeku_authz::{Principal, Role, Scope};
use kimeku_core::config::IpNet;

use crate::{AppError, AppState};

/// Expresión SQL que formatea una columna `timestamptz` como RFC 3339 en UTC
/// (sqlx no decodifica `timestamptz` sin las features `time`/`chrono`).
/// Uso: `concat!("SELECT ", rfc3339!("u.created_at"), " AS created_at FROM users u")`.
macro_rules! rfc3339 {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            " AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"
        )
    };
}
pub(crate) use rfc3339;

/// Nombre de la cookie de sesión con `public_url` http (desarrollo).
pub const SESSION_COOKIE: &str = "kimeku_session";
/// Nombre de la cookie de sesión con `public_url` https (prefijo `__Host-`).
pub const SESSION_COOKIE_SECURE: &str = "__Host-kimeku_session";

/// Nombre de la cookie de sesión según la configuración.
pub fn session_cookie_name(config: &kimeku_core::Config) -> &'static str {
    if config.is_https() {
        SESSION_COOKIE_SECURE
    } else {
        SESSION_COOKIE
    }
}
pub const CSRF_HEADER: &str = "x-csrf-token";
pub const API_KEY_HEADER: &str = "x-api-key";

/// Usuario autenticado (obligatorio). Responde 401 si no hay credenciales válidas.
#[derive(Debug, Clone)]
pub struct Auth(pub Principal);

/// Usuario autenticado (opcional).
#[derive(Debug, Clone)]
pub struct MaybeAuth(pub Option<Principal>);

/// Datos de la sesión actual (si la petición llegó con cookie).
#[derive(Debug, Clone)]
pub struct SessionInfo {
    pub session_id: String,
    pub csrf_token: String,
}

impl FromRequestParts<AppState> for Auth {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        match authenticate(parts, state).await? {
            Some(p) => Ok(Auth(p)),
            None => Err(AppError::Unauthorized),
        }
    }
}

impl FromRequestParts<AppState> for MaybeAuth {
    type Rejection = AppError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &AppState,
    ) -> Result<Self, Self::Rejection> {
        Ok(MaybeAuth(authenticate(parts, state).await?))
    }
}

/// IP del cliente.
///
/// Por defecto, la de la conexión TCP (`into_make_service_with_connect_info`); las cabeceras
/// `X-Forwarded-For` / `Forwarded` se **ignoran** (cualquiera puede enviarlas).
///
/// Detrás de un proxy inverso hay que declararlo en `trusted_proxies` (CIDR): solo cuando
/// la conexión llega desde una de esas redes se recorre `X-Forwarded-For` (o, si no está,
/// los `for=` de `Forwarded`) de derecha a izquierda saltando los proxies de confianza, y
/// se toma la primera entrada que no lo es. Las entradas de la izquierda (que el cliente
/// puede inventar) nunca se usan si hay una no confiable más a la derecha. Sin esa
/// configuración, todas las peticiones llegan con la IP del proxy y comparten sus
/// límites de intentos.
///
/// `None` si no hay información de conexión (tests).
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub Option<IpAddr>);

impl<S> FromRequestParts<S> for ClientIp
where
    S: Send + Sync,
    AppState: FromRef<S>,
{
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        let peer = parts
            .extensions
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0.ip());
        let Some(peer) = peer else {
            return Ok(ClientIp(None));
        };
        let state = AppState::from_ref(state);
        if state.config.trusted_proxies.is_empty() {
            return Ok(ClientIp(Some(peer.to_canonical())));
        }
        let trusted = state.config.trusted_proxy_nets();
        Ok(ClientIp(Some(resolve_client_ip(
            peer,
            &parts.headers,
            &trusted,
        ))))
    }
}

fn is_trusted(ip: IpAddr, trusted: &[IpNet]) -> bool {
    let ip = ip.to_canonical();
    trusted.iter().any(|n| n.contains(&ip))
}

/// Interpreta una entrada de `X-Forwarded-For` / `Forwarded: for=`: IP, `IP:puerto`,
/// `[IPv6]` o `[IPv6]:puerto`, con o sin comillas.
fn parse_forwarded_ip(raw: &str) -> Option<IpAddr> {
    let s = raw.trim().trim_matches('"');
    if let Ok(ip) = s.parse::<IpAddr>() {
        return Some(ip.to_canonical());
    }
    if let Some(rest) = s.strip_prefix('[') {
        let (inner, _) = rest.split_once(']')?;
        return inner.parse::<IpAddr>().ok().map(|i| i.to_canonical());
    }
    if let Ok(sa) = s.parse::<SocketAddr>() {
        return Some(sa.ip().to_canonical());
    }
    None
}

/// Lista de saltos (de izquierda a derecha) según `X-Forwarded-For` o `Forwarded`.
/// `None` en una entrada que no es una IP (p. ej. `unknown` u ofuscada).
fn forwarded_chain(headers: &HeaderMap) -> Vec<Option<IpAddr>> {
    let xff: Vec<&str> = headers
        .get_all("x-forwarded-for")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .collect();
    if !xff.is_empty() {
        return xff
            .iter()
            .flat_map(|v| v.split(','))
            .map(parse_forwarded_ip)
            .collect();
    }
    headers
        .get_all(axum::http::header::FORWARDED)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .filter_map(|element| {
            element.split(';').find_map(|pair| {
                let (k, v) = pair.split_once('=')?;
                k.trim()
                    .eq_ignore_ascii_case("for")
                    .then(|| parse_forwarded_ip(v))
            })
        })
        .collect()
}

/// IP del cliente a partir del par TCP y las cabeceras de proxy (ver [`ClientIp`]).
pub fn resolve_client_ip(peer: IpAddr, headers: &HeaderMap, trusted: &[IpNet]) -> IpAddr {
    let peer = peer.to_canonical();
    if !is_trusted(peer, trusted) {
        return peer;
    }
    let mut candidate = peer;
    for hop in forwarded_chain(headers).into_iter().rev() {
        match hop {
            // Entrada ilegible: no se puede seguir confiando en lo que hay a su izquierda.
            None => return candidate,
            Some(ip) if is_trusted(ip, trusted) => candidate = ip,
            Some(ip) => return ip,
        }
    }
    // Todos los saltos son proxies de confianza: el más lejano.
    candidate
}

/// User-Agent de la petición (recortado al guardarlo).
#[derive(Debug, Clone)]
pub struct UserAgent(pub Option<String>);

impl<S: Send + Sync> FromRequestParts<S> for UserAgent {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(UserAgent(
            parts
                .headers
                .get(axum::http::header::USER_AGENT)
                .and_then(|v| v.to_str().ok())
                .map(|s| s.chars().take(300).collect()),
        ))
    }
}

fn is_safe_method(m: &Method) -> bool {
    matches!(*m, Method::GET | Method::HEAD | Method::OPTIONS)
}

async fn authenticate(parts: &mut Parts, state: &AppState) -> Result<Option<Principal>, AppError> {
    // 1) API key
    let header_key = parts
        .headers
        .get(API_KEY_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .or_else(|| {
            parts
                .headers
                .get(axum::http::header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .filter(|t| api_key::looks_like_api_key(t))
                .map(str::to_owned)
        });
    if let Some(key) = header_key {
        return match api_key::verify(&state.pool, &key).await? {
            Some(p) => Ok(Some(p)),
            None => Err(AppError::Unauthorized),
        };
    }

    // 2) Cookie de sesión
    let jar = axum_extra::extract::cookie::CookieJar::from_headers(&parts.headers);
    let Some(token) = jar
        .get(session_cookie_name(&state.config))
        .map(|c| c.value().to_owned())
    else {
        return Ok(None);
    };
    let Some((principal, info)) = session::lookup(state, &token).await? else {
        return Ok(None);
    };
    if !is_safe_method(&parts.method) {
        let sent = parts
            .headers
            .get(CSRF_HEADER)
            .and_then(|v| v.to_str().ok())
            .unwrap_or("");
        if !kimeku_core::crypto::ct_eq(sent.as_bytes(), info.csrf_token.as_bytes()) {
            return Err(AppError::CsrfInvalid);
        }
    }
    parts.extensions.insert(info);
    Ok(Some(principal))
}

/// Carga los datos de autorización de un usuario activo.
pub(crate) async fn load_principal(
    pool: &sqlx::PgPool,
    user_id: &str,
    scopes: Option<Vec<Scope>>,
    api_key_id: Option<String>,
) -> Result<Option<Principal>, sqlx::Error> {
    let row: Option<(String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT id, org_id, role, client_id FROM users WHERE id = $1 AND disabled_at IS NULL",
    )
    .bind(user_id)
    .fetch_optional(pool)
    .await?;
    let Some((id, org_id, role, client_id)) = row else {
        return Ok(None);
    };
    let Some(role) = Role::parse(&role) else {
        return Ok(None);
    };
    let area_ids: Vec<String> =
        sqlx::query_scalar("SELECT area_id FROM area_members WHERE user_id = $1")
            .bind(&id)
            .fetch_all(pool)
            .await?;
    Ok(Some(Principal {
        user_id: id,
        org_id,
        role,
        client_id,
        area_ids,
        scopes,
        api_key_id,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nets(list: &[&str]) -> Vec<IpNet> {
        list.iter()
            .map(|s| kimeku_core::config::parse_cidr(s).unwrap())
            .collect()
    }

    fn headers(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut h = HeaderMap::new();
        for (k, v) in pairs {
            h.append(
                axum::http::HeaderName::from_bytes(k.as_bytes()).unwrap(),
                v.parse().unwrap(),
            );
        }
        h
    }

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

    #[test]
    fn forwarded_headers_ignored_without_trusted_peer() {
        let h = headers(&[("x-forwarded-for", "1.2.3.4")]);
        assert_eq!(resolve_client_ip(ip("9.9.9.9"), &h, &[]), ip("9.9.9.9"));
        let t = nets(&["10.0.0.0/8"]);
        assert_eq!(resolve_client_ip(ip("9.9.9.9"), &h, &t), ip("9.9.9.9"));
    }

    #[test]
    fn rightmost_untrusted_entry_wins() {
        let t = nets(&["10.0.0.0/8", "127.0.0.1"]);
        // El cliente inventa 6.6.6.6 a la izquierda; el proxy añade la IP real.
        let h = headers(&[("x-forwarded-for", "6.6.6.6, 1.2.3.4, 10.0.0.2")]);
        assert_eq!(resolve_client_ip(ip("127.0.0.1"), &h, &t), ip("1.2.3.4"));
        // Varias cabeceras se concatenan en orden.
        let h = headers(&[
            ("x-forwarded-for", "6.6.6.6"),
            ("x-forwarded-for", "1.2.3.4:5555"),
        ]);
        assert_eq!(resolve_client_ip(ip("10.1.1.1"), &h, &t), ip("1.2.3.4"));
        // Sin cabecera: la IP del proxy.
        assert_eq!(
            resolve_client_ip(ip("10.1.1.1"), &HeaderMap::new(), &t),
            ip("10.1.1.1")
        );
        // Entrada ilegible: se queda con el último salto de confianza.
        let h = headers(&[("x-forwarded-for", "1.2.3.4, unknown")]);
        assert_eq!(resolve_client_ip(ip("10.1.1.1"), &h, &t), ip("10.1.1.1"));
    }

    #[test]
    fn rfc7239_forwarded() {
        let t = nets(&["::1"]);
        let h = headers(&[(
            "forwarded",
            "for=6.6.6.6, for=\"[2001:db8::1]:4711\";proto=https",
        )]);
        assert_eq!(resolve_client_ip(ip("::1"), &h, &t), ip("2001:db8::1"));
        // X-Forwarded-For tiene prioridad.
        let h = headers(&[("forwarded", "for=6.6.6.6"), ("x-forwarded-for", "5.5.5.5")]);
        assert_eq!(resolve_client_ip(ip("::1"), &h, &t), ip("5.5.5.5"));
    }

    #[test]
    fn cookie_name_depends_on_scheme() {
        let mut c = kimeku_core::Config::default();
        assert_eq!(session_cookie_name(&c), SESSION_COOKIE);
        c.public_url = "https://k.example.com".into();
        assert_eq!(session_cookie_name(&c), SESSION_COOKIE_SECURE);
    }
}
