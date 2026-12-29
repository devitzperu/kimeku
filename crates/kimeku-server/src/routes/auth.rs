//! Autenticación: login, logout, perfil, cambio de contraseña, registro e invitaciones.
//!
//! - Login con email y contraseña (Argon2id). Si el usuario no existe se verifica
//!   igualmente contra un hash ficticio para igualar tiempos. Las cuentas desactivadas y de servicio no inician sesión.
//! - Límite de intentos en memoria por `IP + email` y, aparte, por cuenta (ver
//!   [`crate::auth::rate_limit`]; es **por instancia**). Responde 429 con `Retry-After`.
//!   Detrás de un proxy inverso, declararlo en `trusted_proxies` (ver [`ClientIp`]).
//! - Todo cálculo de hash pasa por el semáforo global de contraseñas: si está saturado,
//!   503 con `Retry-After` (ver [`kimeku_core::password`]).
//! - Registro abierto solo con `KIMEKU_OPEN_SIGNUP=true` (crea `VIEWER`). El primer
//!   administrador lo crea el CLI (`kimeku user create --admin`), nunca el registro.
//! - Invitaciones: token de un solo uso con caducidad; en la BD solo su SHA-256. Solo
//!   valen mientras quien invitó siga siendo ADMIN activo de la organización. Límite de
//!   peticiones por IP en consultar/aceptar; el token se valida antes de calcular el hash.

use std::sync::LazyLock;
use std::time::Duration;

use axum::Extension;
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum_extra::extract::cookie::CookieJar;
use kimeku_authz::{Action, Kind, Principal, Resource, Role, Scope, can};
use kimeku_core::password::verify_password_async;
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::users::{
    MAX_EMAIL_LEN, MAX_PASSWORD_BYTES, hash_password_blocking, normalize_email, validate_name,
    validate_new_password,
};
use crate::activity::{self, Entry};
use crate::auth::{
    Auth, ClientIp, MaybeAuth, SessionInfo, UserAgent, invitation, load_principal, rate_limit,
    rfc3339, session,
};
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

pub fn router() -> OpenApiRouter<AppState> {
    // Evita que el primer login fallido tarde más (cálculo perezoso del hash ficticio).
    let _ = &*DUMMY_HASH;
    OpenApiRouter::new()
        .routes(routes!(login))
        .routes(routes!(logout))
        .routes(routes!(me))
        .routes(routes!(grantable_scopes))
        .routes(routes!(change_password))
        .routes(routes!(register))
        .routes(routes!(get_invitation))
        .routes(routes!(accept_invitation))
}

/// Hash Argon2id de una contraseña que nadie conoce: se verifica cuando el usuario no
/// existe o no tiene contraseña, para que el tiempo de respuesta no lo delate.
static DUMMY_HASH: LazyLock<String> = LazyLock::new(|| {
    let mut b = [0u8; 32];
    kimeku_core::crypto::fill_random(&mut b);
    kimeku_core::password::hash_password(&hex::encode(b)).unwrap_or_default()
});

// ───────────────────────── Tipos ─────────────────────────

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LoginRequest {
    pub email: String,
    pub password: String,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AreaRef {
    pub id: String,
    pub name: String,
}

/// Perfil del usuario autenticado.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MeResponse {
    pub id: String,
    pub name: String,
    pub email: String,
    #[schema(value_type = crate::routes::users::UserRole)]
    pub role: String,
    pub client_id: Option<String>,
    pub org_id: String,
    pub areas: Vec<AreaRef>,
    /// Token para la cabecera `X-CSRF-Token` (solo con sesión de navegador).
    pub csrf_token: Option<String>,
    /// `session` | `api_key`
    pub auth_method: String,
    /// Scopes de la API key (solo con `api_key`).
    pub scopes: Option<Vec<String>>,
}

/// Scope que quien consulta puede conceder a una API key.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ScopeOption {
    /// Identificador (`read:processes`, ...).
    pub scope: String,
    pub label: String,
    /// `true` en los scopes `read:*`.
    pub read_only: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChangePasswordRequest {
    pub current_password: String,
    pub new_password: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegisterRequest {
    pub name: String,
    pub email: String,
    pub password: String,
}

/// Datos públicos de una invitación válida.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct InvitationInfo {
    pub email: String,
    #[schema(value_type = crate::routes::users::UserRole)]
    pub role: String,
    pub organization_name: String,
    pub client_name: Option<String>,
    pub expires_at: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AcceptInvitationRequest {
    pub name: String,
    pub password: String,
}

// ───────────────────────── Utilidades ─────────────────────────

fn too_many_requests(retry_after: Duration) -> Response {
    let mut resp = AppError::TooManyRequests.into_response();
    let secs = retry_after.as_secs().max(1);
    if let Ok(v) = HeaderValue::from_str(&secs.to_string()) {
        resp.headers_mut().insert(header::RETRY_AFTER, v);
    }
    resp
}

/// Construye el perfil del principal (con el CSRF de la sesión, si la hay).
pub(crate) async fn build_me(
    state: &AppState,
    p: &Principal,
    csrf_token: Option<String>,
) -> AppResult<MeResponse> {
    let (name, email): (String, String) =
        sqlx::query_as("SELECT name, email::text FROM users WHERE id = $1 AND org_id = $2")
            .bind(&p.user_id)
            .bind(&p.org_id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(AppError::Unauthorized)?;
    let areas: Vec<AreaRef> = sqlx::query_as(
        "SELECT a.id, a.name FROM area_members m JOIN areas a ON a.id = m.area_id
         WHERE m.user_id = $1 AND a.org_id = $2 ORDER BY a.name, a.id",
    )
    .bind(&p.user_id)
    .bind(&p.org_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(MeResponse {
        id: p.user_id.clone(),
        name,
        email,
        role: p.role.as_str().to_owned(),
        client_id: p.client_id.clone(),
        org_id: p.org_id.clone(),
        areas,
        csrf_token,
        auth_method: if p.api_key_id.is_some() {
            "api_key"
        } else {
            "session"
        }
        .to_owned(),
        scopes: p
            .scopes
            .as_ref()
            .map(|s| s.iter().map(|x| x.as_str().to_owned()).collect()),
    })
}

/// Crea la sesión y arma la respuesta con la cookie.
async fn start_session(
    state: &AppState,
    jar: CookieJar,
    principal: &Principal,
    user_agent: Option<&str>,
    ip: Option<std::net::IpAddr>,
    status: StatusCode,
) -> AppResult<Response> {
    let (token, csrf) = session::create(state, &principal.user_id, user_agent, ip).await?;
    let me = build_me(state, principal, Some(csrf)).await?;
    Ok((status, jar.add(session::cookie(state, token)), Json(me)).into_response())
}

fn new_user_principal(
    user_id: String,
    org_id: String,
    role: Role,
    client_id: Option<String>,
) -> Principal {
    Principal {
        user_id,
        org_id,
        role,
        client_id,
        area_ids: Vec::new(),
        scopes: None,
        api_key_id: None,
    }
}

/// Verifica fuera del hilo async, limitado por el semáforo global (503 si está saturado).
async fn verify_blocking(password: String, hash: String) -> AppResult<bool> {
    Ok(verify_password_async(password, hash).await?)
}

// ───────────────────────── Login / logout / perfil ─────────────────────────

type LoginRow = (String, Option<String>, bool, bool);

#[utoipa::path(
    post, path = "/auth/login", tag = "auth",
    request_body = LoginRequest,
    responses(
        (status = 200, description = "Sesión iniciada (cookie `kimeku_session`)", body = MeResponse),
        (status = 400, body = ErrorBody),
        (status = 401, description = "Credenciales inválidas", body = ErrorBody),
        (status = 429, description = "Demasiados intentos (cabecera Retry-After)", body = ErrorBody),
        (status = 503, description = "Servidor ocupado calculando contraseñas (Retry-After)", body = ErrorBody),
    )
)]
async fn login(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    UserAgent(ua): UserAgent,
    jar: CookieJar,
    Json(req): Json<LoginRequest>,
) -> AppResult<Response> {
    let email = req.email.trim().to_lowercase();
    if email.is_empty()
        || email.len() > MAX_EMAIL_LEN
        || req.password.is_empty()
        || req.password.len() > MAX_PASSWORD_BYTES
    {
        return Err(AppError::bad_request("email o contraseña no válidos"));
    }
    // Los intentos se reservan antes de verificar (atómico) y se liberan si aciertan.
    let limiter_key = format!("{}|{email}", rate_limit::ip_bucket(ip));
    if let Err(retry) = rate_limit::LOGIN.check(&limiter_key) {
        return Ok(too_many_requests(retry));
    }
    if let Err(retry) = rate_limit::LOGIN_ACCOUNT.check(&email) {
        return Ok(too_many_requests(retry));
    }

    let row: Option<LoginRow> = sqlx::query_as(
        "SELECT id, password_hash, disabled_at IS NOT NULL, is_service
         FROM users WHERE email = $1::citext ORDER BY created_at LIMIT 1",
    )
    .bind(&email)
    .fetch_optional(&state.pool)
    .await?;
    let stored = row
        .as_ref()
        .and_then(|r| r.1.clone())
        .unwrap_or_else(|| DUMMY_HASH.clone());
    let has_real_hash = row.as_ref().is_some_and(|r| r.1.is_some());
    let valid = verify_blocking(req.password.clone(), stored).await?;

    let user_id = match &row {
        Some((id, _, disabled, service)) if valid && has_real_hash && !disabled && !service => {
            id.clone()
        }
        // El intento ya quedó contado al reservarlo en `check`.
        _ => return Err(AppError::Unauthorized),
    };
    rate_limit::LOGIN.record_success(&limiter_key);
    rate_limit::LOGIN_ACCOUNT.record_success(&email);

    let Some(principal) = load_principal(&state.pool, &user_id, None, None).await? else {
        return Err(AppError::Unauthorized);
    };
    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE users SET last_login_at = now() WHERE id = $1")
        .bind(&user_id)
        .execute(&mut *tx)
        .await?;
    activity::record(
        &mut tx,
        &principal,
        Entry {
            entity_type: "user",
            entity_id: &user_id,
            action: "login",
            before: None,
            after: Some(json!({
                "method": "password",
                "ip": ip.map(|i| i.to_string()),
            })),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    tracing::info!(user_id = %user_id, "inicio de sesión");
    start_session(&state, jar, &principal, ua.as_deref(), ip, StatusCode::OK).await
}

#[utoipa::path(
    post, path = "/auth/logout", tag = "auth",
    responses(
        (status = 204, description = "Sesión cerrada (borra la cookie)"),
        (status = 403, description = "Falta X-CSRF-Token", body = ErrorBody),
    )
)]
async fn logout(
    State(state): State<AppState>,
    MaybeAuth(p): MaybeAuth,
    session_info: Option<Extension<SessionInfo>>,
    jar: CookieJar,
) -> AppResult<Response> {
    if let (Some(p), Some(Extension(info))) = (p, session_info) {
        let mut tx = state.pool.begin().await?;
        sqlx::query(
            "UPDATE sessions SET revoked_at = now()
             WHERE id = $1 AND user_id = $2 AND revoked_at IS NULL",
        )
        .bind(&info.session_id)
        .bind(&p.user_id)
        .execute(&mut *tx)
        .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "user",
                entity_id: &p.user_id,
                action: "logout",
                before: None,
                after: None,
                reason: None,
            },
        )
        .await?;
        tx.commit().await?;
    }
    Ok((
        StatusCode::NO_CONTENT,
        jar.add(session::removal_cookie(&state)),
    )
        .into_response())
}

#[utoipa::path(
    get, path = "/auth/me", tag = "auth",
    responses(
        (status = 200, body = MeResponse),
        (status = 401, body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn me(
    State(state): State<AppState>,
    Auth(p): Auth,
    session_info: Option<Extension<SessionInfo>>,
) -> AppResult<Json<MeResponse>> {
    can(
        &p,
        Action::Read,
        &Resource::User {
            org_id: p.org_id.clone(),
            user_id: p.user_id.clone(),
        },
    )?;
    let csrf = session_info.map(|Extension(i)| i.csrf_token);
    Ok(Json(build_me(&state, &p, csrf).await?))
}

/// Scopes que quien consulta puede conceder a una API key propia (según su rol). Vacío
/// para `CLIENT` y con una API key (las claves se crean solo con sesión de navegador).
#[utoipa::path(
    get, path = "/auth/scopes", tag = "auth",
    responses(
        (status = 200, body = Vec<ScopeOption>),
        (status = 401, body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn grantable_scopes(Auth(p): Auth) -> AppResult<Json<Vec<ScopeOption>>> {
    let may_create = can(
        &p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::ApiKey,
        },
    )
    .is_ok();
    // Las claves solo se crean con sesión de navegador (`POST /api/api-keys`): con una API
    // key o sin permiso para crearlas (`CLIENT`), no hay nada que conceder.
    let scopes = if may_create && p.api_key_id.is_none() {
        Scope::grantable_by(&p)
    } else {
        Vec::new()
    };
    Ok(Json(
        scopes
            .into_iter()
            .map(|s| ScopeOption {
                scope: s.as_str().to_owned(),
                label: s.label().to_owned(),
                read_only: s.is_read(),
            })
            .collect(),
    ))
}

#[utoipa::path(
    post, path = "/auth/password", tag = "auth",
    request_body = ChangePasswordRequest,
    responses(
        (status = 204, description = "Contraseña cambiada; se cierran las demás sesiones"),
        (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody),
        (status = 403, description = "Con API key o sin CSRF", body = ErrorBody),
        (status = 429, body = ErrorBody),
        (status = 503, description = "Servidor ocupado calculando contraseñas (Retry-After)", body = ErrorBody),
    ),
    security(("session" = []))
)]
async fn change_password(
    State(state): State<AppState>,
    Auth(p): Auth,
    session_info: Option<Extension<SessionInfo>>,
    Json(req): Json<ChangePasswordRequest>,
) -> AppResult<Response> {
    // Solo con sesión de navegador: una API key no cambia la contraseña de su dueño.
    let Some(Extension(info)) = session_info else {
        return Err(AppError::Forbidden);
    };
    if p.api_key_id.is_some() {
        return Err(AppError::Forbidden);
    }
    can(
        &p,
        Action::Update,
        &Resource::User {
            org_id: p.org_id.clone(),
            user_id: p.user_id.clone(),
        },
    )?;
    let limiter_key = format!("pwd|{}", p.user_id);
    if let Err(retry) = rate_limit::PASSWORD_CHANGE.check(&limiter_key) {
        return Ok(too_many_requests(retry));
    }
    if req.current_password.len() > MAX_PASSWORD_BYTES {
        return Err(AppError::bad_request("contraseña actual incorrecta"));
    }
    validate_new_password(&req.new_password)?;
    if req.new_password == req.current_password {
        return Err(AppError::bad_request(
            "la nueva contraseña debe ser distinta de la actual",
        ));
    }
    let stored: Option<String> =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1 AND org_id = $2")
            .bind(&p.user_id)
            .bind(&p.org_id)
            .fetch_optional(&state.pool)
            .await?
            .flatten();
    let Some(stored) = stored else {
        return Err(AppError::bad_request("la cuenta no tiene contraseña"));
    };
    if !verify_blocking(req.current_password.clone(), stored.clone()).await? {
        // Ya contado al reservar en `check`.
        return Err(AppError::bad_request("contraseña actual incorrecta"));
    }
    rate_limit::PASSWORD_CHANGE.record_success(&limiter_key);
    let new_hash = hash_password_blocking(req.new_password.clone()).await?;

    let mut tx = state.pool.begin().await?;
    let updated =
        sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1 AND password_hash = $3")
            .bind(&p.user_id)
            .bind(&new_hash)
            .bind(&stored)
            .execute(&mut *tx)
            .await?;
    if updated.rows_affected() != 1 {
        // Cambió en paralelo: que el usuario lo intente de nuevo.
        return Err(AppError::Conflict(
            "la contraseña cambió mientras tanto".into(),
        ));
    }
    let revoked = session::revoke_others(&mut tx, &p.user_id, Some(&info.session_id)).await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "user",
            entity_id: &p.user_id,
            action: "password_changed",
            before: None,
            after: Some(json!({ "revokedSessions": revoked })),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT.into_response())
}

// ───────────────────────── Registro abierto ─────────────────────────

#[utoipa::path(
    post, path = "/auth/register", tag = "auth",
    request_body = RegisterRequest,
    responses(
        (status = 201, description = "Cuenta VIEWER creada y sesión iniciada", body = MeResponse),
        (status = 400, body = ErrorBody),
        (status = 403, description = "Registro abierto deshabilitado", body = ErrorBody),
        (status = 409, body = ErrorBody),
        (status = 429, body = ErrorBody),
        (status = 503, description = "Servidor ocupado calculando contraseñas (Retry-After)", body = ErrorBody),
    )
)]
async fn register(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    UserAgent(ua): UserAgent,
    jar: CookieJar,
    Json(req): Json<RegisterRequest>,
) -> AppResult<Response> {
    if !state.config.open_signup {
        return Err(AppError::Forbidden);
    }
    let limiter_key = format!("register|{}", rate_limit::ip_bucket(ip));
    // Cada intento cuenta (`check` lo reserva y nunca se libera): limita la creación masiva.
    if let Err(retry) = rate_limit::REGISTER.check(&limiter_key) {
        return Ok(too_many_requests(retry));
    }

    let name = validate_name(&req.name)?;
    let email = normalize_email(&req.email)?;
    validate_new_password(&req.password)?;

    // Instalación de una sola organización: la más antigua. El primer ADMIN lo crea el CLI.
    let org_id: Option<String> =
        sqlx::query_scalar("SELECT id FROM organizations ORDER BY created_at, id LIMIT 1")
            .fetch_optional(&state.pool)
            .await?;
    let Some(org_id) = org_id else {
        return Err(AppError::Conflict(
            "la instalación no está configurada (ejecuta `kimeku setup`)".into(),
        ));
    };
    let hash = hash_password_blocking(req.password.clone()).await?;

    let mut tx = state.pool.begin().await?;
    let user_id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, password_hash, role)
         VALUES ($1, $2, $3, $4, 'VIEWER') RETURNING id",
    )
    .bind(&org_id)
    .bind(&name)
    .bind(&email)
    .bind(&hash)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match AppError::from(e) {
        AppError::Conflict(_) => AppError::Conflict("ya existe una cuenta con ese email".into()),
        other => other,
    })?;
    let principal = new_user_principal(user_id.clone(), org_id, Role::Viewer, None);
    activity::record(
        &mut tx,
        &principal,
        Entry {
            entity_type: "user",
            entity_id: &user_id,
            action: "created",
            before: None,
            after: Some(json!({ "name": name, "email": email, "role": "VIEWER", "via": "signup" })),
            reason: None,
        },
    )
    .await?;
    sqlx::query("UPDATE users SET last_login_at = now() WHERE id = $1")
        .bind(&user_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    start_session(
        &state,
        jar,
        &principal,
        ua.as_deref(),
        ip,
        StatusCode::CREATED,
    )
    .await
}

// ───────────────────────── Invitaciones ─────────────────────────

#[utoipa::path(
    get, path = "/auth/invitations/{token}", tag = "auth",
    params(("token" = String, Path, description = "Token de la invitación")),
    responses(
        (status = 200, body = InvitationInfo),
        (status = 404, description = "No existe, caducó, ya se usó o quien invitó ya no es ADMIN", body = ErrorBody),
        (status = 429, description = "Demasiadas peticiones desde esta IP (Retry-After)", body = ErrorBody),
    )
)]
async fn get_invitation(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Path(token): Path<String>,
) -> AppResult<Response> {
    if let Err(retry) = invitation_rate_limit(ip) {
        return Ok(too_many_requests(retry));
    }
    if !invitation::is_well_formed(&token) {
        return Err(AppError::NotFound);
    }
    let info: Option<InvitationInfo> = sqlx::query_as(concat!(
        "SELECT i.email::text AS email, i.role, o.name AS organization_name, c.name AS client_name, ",
        rfc3339!("i.expires_at"),
        " AS expires_at
         FROM invitations i
         JOIN organizations o ON o.id = i.org_id
         LEFT JOIN clients c ON c.id = i.client_id
         JOIN users inv ON inv.id = i.invited_by AND inv.org_id = i.org_id
         WHERE i.token_hash = $1 AND i.accepted_at IS NULL AND i.expires_at > now()
           AND inv.role = 'ADMIN' AND inv.disabled_at IS NULL"
    ))
    .bind(invitation::hash_token(&token))
    .fetch_optional(&state.pool)
    .await?;
    info.map(|i| Json(i).into_response())
        .ok_or(AppError::NotFound)
}

/// Límite por IP de las rutas públicas de invitaciones (cada petición cuenta). Sin
/// información de conexión (solo en tests) no se aplica.
fn invitation_rate_limit(ip: Option<std::net::IpAddr>) -> Result<(), Duration> {
    match ip {
        Some(_) => rate_limit::INVITATION.check(&format!("inv|{}", rate_limit::ip_bucket(ip))),
        None => Ok(()),
    }
}

/// Condición SQL de una invitación utilizable (alias `i` = invitations, `inv` = quien
/// invitó): pendiente, no caducada y con quien invitó todavía ADMIN activo de la organización.
const USABLE_INVITATION_SQL: &str =
    "i.token_hash = $1 AND i.accepted_at IS NULL AND i.expires_at > now()
       AND inv.org_id = i.org_id AND inv.role = 'ADMIN' AND inv.disabled_at IS NULL";

type AcceptedRow = (
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

#[utoipa::path(
    post, path = "/auth/invitations/{token}/accept", tag = "auth",
    params(("token" = String, Path, description = "Token de la invitación")),
    request_body = AcceptInvitationRequest,
    responses(
        (status = 201, description = "Cuenta creada y sesión iniciada", body = MeResponse),
        (status = 400, body = ErrorBody),
        (status = 404, description = "No existe, caducó, ya se usó o quien invitó ya no es ADMIN", body = ErrorBody),
        (status = 409, description = "Ya existe una cuenta con ese email", body = ErrorBody),
        (status = 429, description = "Demasiadas peticiones desde esta IP (Retry-After)", body = ErrorBody),
        (status = 503, description = "Servidor ocupado calculando contraseñas (Retry-After)", body = ErrorBody),
    )
)]
async fn accept_invitation(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    UserAgent(ua): UserAgent,
    Path(token): Path<String>,
    jar: CookieJar,
    Json(req): Json<AcceptInvitationRequest>,
) -> AppResult<Response> {
    if let Err(retry) = invitation_rate_limit(ip) {
        return Ok(too_many_requests(retry));
    }
    if !invitation::is_well_formed(&token) {
        return Err(AppError::NotFound);
    }
    let name = validate_name(&req.name)?;
    validate_new_password(&req.password)?;
    let token_hash = invitation::hash_token(&token);
    // Validar el token ANTES de calcular el hash: un token inventado no cuesta Argon2.
    let usable: Option<i32> = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT 1 FROM invitations i JOIN users inv ON inv.id = i.invited_by
         WHERE {USABLE_INVITATION_SQL}"
    )))
    .bind(&token_hash)
    .fetch_optional(&state.pool)
    .await?;
    if usable.is_none() {
        return Err(AppError::NotFound);
    }
    let hash = hash_password_blocking(req.password.clone()).await?;

    let mut tx = state.pool.begin().await?;
    // Bloquea la invitación (un solo uso incluso en paralelo) y comparte el bloqueo de quien
    // invitó: si en paralelo le quitan el rol ADMIN, uno de los dos espera al otro.
    let row: Option<AcceptedRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT i.id, i.org_id, i.email::text, i.role, i.client_id, i.invited_by
         FROM invitations i JOIN users inv ON inv.id = i.invited_by
         WHERE {USABLE_INVITATION_SQL}
         FOR UPDATE OF i FOR SHARE OF inv"
    )))
    .bind(&token_hash)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((inv_id, org_id, email, role, client_id, invited_by)) = row else {
        return Err(AppError::NotFound);
    };
    sqlx::query("UPDATE invitations SET accepted_at = now() WHERE id = $1")
        .bind(&inv_id)
        .execute(&mut *tx)
        .await?;
    let role = Role::parse(&role)
        .ok_or_else(|| AppError::Internal(anyhow::anyhow!("rol desconocido en invitación")))?;
    let user_id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, password_hash, role, client_id, last_login_at)
         VALUES ($1, $2, $3, $4, $5, $6, now()) RETURNING id",
    )
    .bind(&org_id)
    .bind(&name)
    .bind(&email)
    .bind(&hash)
    .bind(role.as_str())
    .bind(&client_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(|e| match AppError::from(e) {
        AppError::Conflict(_) => AppError::Conflict("ya existe una cuenta con ese email".into()),
        other => other,
    })?;
    let principal = new_user_principal(user_id.clone(), org_id, role, client_id.clone());
    activity::record(
        &mut tx,
        &principal,
        Entry {
            entity_type: "user",
            entity_id: &user_id,
            action: "created",
            before: None,
            after: Some(json!({
                "name": name, "email": email, "role": role.as_str(), "clientId": client_id,
                "via": "invitation", "invitationId": inv_id, "invitedBy": invited_by,
            })),
            reason: None,
        },
    )
    .await?;
    activity::record(
        &mut tx,
        &principal,
        Entry {
            entity_type: "invitation",
            entity_id: &inv_id,
            action: "accepted",
            before: None,
            after: Some(json!({ "userId": user_id })),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    start_session(
        &state,
        jar,
        &principal,
        ua.as_deref(),
        ip,
        StatusCode::CREATED,
    )
    .await
}
