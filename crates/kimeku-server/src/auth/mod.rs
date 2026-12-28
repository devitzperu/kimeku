//! Autenticación (quién eres). La autorización (qué puedes hacer) es `kimeku_authz::can`.
//!
//! Dos vías:
//! - **Sesión de navegador**: cookie `kimeku_session` (HttpOnly, SameSite=Lax, Secure en https).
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

use axum::extract::FromRequestParts;
use axum::http::Method;
use axum::http::request::Parts;
use kimeku_authz::{Principal, Role, Scope};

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

pub const SESSION_COOKIE: &str = "kimeku_session";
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

/// IP del cliente según la conexión TCP (`into_make_service_with_connect_info`).
///
/// No se confía en `X-Forwarded-For`: detrás de un proxy inverso todas las peticiones
/// llegan con la IP del proxy. `None` si no hay información de conexión (tests).
#[derive(Debug, Clone, Copy)]
pub struct ClientIp(pub Option<IpAddr>);

impl<S: Send + Sync> FromRequestParts<S> for ClientIp {
    type Rejection = std::convert::Infallible;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        Ok(ClientIp(
            parts
                .extensions
                .get::<ConnectInfo<SocketAddr>>()
                .map(|c| c.0.ip()),
        ))
    }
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
    let Some(token) = jar.get(SESSION_COOKIE).map(|c| c.value().to_owned()) else {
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
            return Err(AppError::Forbidden);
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
