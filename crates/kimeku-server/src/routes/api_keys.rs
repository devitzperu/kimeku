//! API keys por usuario.
//!
//! - `GET /api-keys`: las propias; un ADMIN con `?all=true` ve todas las de la organización.
//! - `POST /api-keys`: crea una clave propia, **solo con sesión de navegador** (403 con
//!   API key: una clave robada no puede fabricar otras que sobrevivan a su revocación).
//!   Los scopes deben estar permitidos para el rol (`Scope::allowed_for_role`). La clave
//!   en texto se devuelve UNA sola vez.
//! - `DELETE /api-keys/{id}`: revoca (dueño o ADMIN).
//!
//! Formato y verificación en [`crate::auth::api_key`] (SHA-256; claves bcrypt de la v0 compatibles).

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use kimeku_authz::{Action, Kind, Principal, Resource, Scope, can};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::auth::{Auth, api_key, rfc3339};
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_keys, create_key))
        .routes(routes!(revoke_key))
}

const MAX_NAME_CHARS: usize = 100;
/// Caducidad máxima: 5 años.
const MAX_EXPIRY_DAYS: i64 = 5 * 366;

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ApiKeyView {
    pub id: String,
    pub name: String,
    /// Parte pública de la clave (`kmk_xxxxxxxx`), para reconocerla.
    pub prefix: String,
    pub scopes: Vec<String>,
    pub user_id: String,
    pub user_name: String,
    /// Clave de la v0 todavía sin migrar a SHA-256.
    pub legacy: bool,
    pub last_used_at: Option<String>,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
    pub created_at: String,
}

const VIEW_SQL: &str = concat!(
    "SELECT k.id, k.name, k.prefix, k.scopes, k.user_id, u.name AS user_name,
            (k.hash_algo = 'bcrypt') AS legacy, ",
    rfc3339!("k.last_used_at"),
    " AS last_used_at, ",
    rfc3339!("k.expires_at"),
    " AS expires_at, ",
    rfc3339!("k.revoked_at"),
    " AS revoked_at, ",
    rfc3339!("k.created_at"),
    " AS created_at
     FROM api_keys k JOIN users u ON u.id = k.user_id"
);

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ListKeysQuery {
    /// Solo ADMIN: todas las claves de la organización.
    pub all: Option<bool>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateKeyRequest {
    pub name: String,
    /// P. ej. `["read:processes", "write:bitacora"]`.
    pub scopes: Vec<String>,
    /// Caducidad (RFC 3339, en el futuro). Sin valor: no caduca.
    #[schema(value_type = Option<String>, format = DateTime)]
    pub expires_at: Option<jiff::Timestamp>,
}

/// Clave recién creada: `key` se muestra UNA sola vez.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreatedKey {
    #[serde(flatten)]
    pub api_key: ApiKeyView,
    /// Texto completo de la clave. No se puede volver a consultar.
    pub key: String,
}

#[utoipa::path(
    get, path = "/api-keys", tag = "api-keys",
    params(ListKeysQuery),
    responses(
        (status = 200, body = [ApiKeyView]),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn list_keys(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ListKeysQuery>,
) -> AppResult<Json<Vec<ApiKeyView>>> {
    let kind = Resource::Kind {
        org_id: p.org_id.clone(),
        kind: Kind::ApiKey,
    };
    can(&p, Action::Read, &kind)?;
    let all = q.all.unwrap_or(false);
    if all {
        can(&p, Action::Manage, &kind)?;
    }
    let sql = format!(
        "{VIEW_SQL} WHERE k.org_id = $1 AND ($2 OR k.user_id = $3)
         ORDER BY k.created_at DESC LIMIT 1000"
    );
    let rows: Vec<ApiKeyView> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&p.org_id)
        .bind(all)
        .bind(&p.user_id)
        .fetch_all(&state.pool)
        .await?;
    Ok(Json(rows))
}

/// Valida y normaliza los scopes pedidos.
fn validate_scopes(p: &Principal, requested: &[String]) -> AppResult<Vec<Scope>> {
    if requested.is_empty() {
        return Err(AppError::bad_request("selecciona al menos un scope"));
    }
    if requested.len() > Scope::ALL.len() {
        return Err(AppError::bad_request("demasiados scopes"));
    }
    let mut scopes = Vec::new();
    for s in requested {
        let scope =
            Scope::parse(s.trim()).ok_or_else(|| AppError::bad_request("scope desconocido"))?;
        if !scope.allowed_for_role(p.role) {
            return Err(AppError::bad_request(format!(
                "tu rol no permite conceder el scope '{}'",
                scope.as_str()
            )));
        }
        // Una API key no puede crear otra con más permisos que ella misma.
        if !p.has_scope(scope) {
            return Err(AppError::bad_request(format!(
                "la API key actual no tiene el scope '{}'",
                scope.as_str()
            )));
        }
        if !scopes.contains(&scope) {
            scopes.push(scope);
        }
    }
    Ok(scopes)
}

#[utoipa::path(
    post, path = "/api-keys", tag = "api-keys",
    request_body = CreateKeyRequest,
    responses(
        (status = 201, description = "Creada; `key` se muestra una sola vez", body = CreatedKey),
        (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody),
        (status = 403, description = "Sin permiso, o autenticado con una API key", body = ErrorBody),
    ),
    security(("session" = []))
)]
async fn create_key(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(req): Json<CreateKeyRequest>,
) -> AppResult<(StatusCode, Json<CreatedKey>)> {
    // Una API key no crea API keys: la nueva sobreviviría a la revocación de la original.
    if p.api_key_id.is_some() {
        return Err(AppError::Forbidden);
    }
    can(
        &p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::ApiKey,
        },
    )?;
    can(
        &p,
        Action::Create,
        &Resource::ApiKey {
            org_id: p.org_id.clone(),
            owner_id: p.user_id.clone(),
        },
    )?;
    let name = req.name.trim();
    if name.is_empty()
        || name.chars().count() > MAX_NAME_CHARS
        || name.chars().any(char::is_control)
    {
        return Err(AppError::bad_request(format!(
            "el nombre debe tener entre 1 y {MAX_NAME_CHARS} caracteres"
        )));
    }
    let scopes = validate_scopes(&p, &req.scopes)?;
    let expires_at = match req.expires_at {
        None => None,
        Some(ts) => {
            let now = jiff::Timestamp::now();
            let max = now + jiff::SignedDuration::from_hours(24 * MAX_EXPIRY_DAYS);
            if ts <= now || ts > max {
                return Err(AppError::bad_request(
                    "expiresAt debe estar en el futuro (máximo 5 años)",
                ));
            }
            Some(ts.to_string())
        }
    };
    let scope_strs: Vec<String> = scopes.iter().map(|s| s.as_str().to_owned()).collect();
    let key = api_key::generate();

    let mut tx = state.pool.begin().await?;
    let id: String = sqlx::query_scalar(
        "INSERT INTO api_keys (org_id, user_id, name, prefix, hash_algo, key_hash, scopes, created_by, expires_at)
         VALUES ($1, $2, $3, $4, 'sha256', $5, $6, $2, $7::timestamptz)
         RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&p.user_id)
    .bind(name)
    .bind(&key.prefix)
    .bind(&key.hash)
    .bind(&scope_strs)
    .bind(&expires_at)
    .fetch_one(&mut *tx)
    .await?;
    let view: ApiKeyView =
        sqlx::query_as(sqlx::AssertSqlSafe(format!("{VIEW_SQL} WHERE k.id = $1")))
            .bind(&id)
            .fetch_one(&mut *tx)
            .await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "api_key",
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(json!({
                "name": name, "prefix": key.prefix, "scopes": scope_strs,
                "expiresAt": view.expires_at, "userId": p.user_id,
            })),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(CreatedKey {
            api_key: view,
            key: key.plaintext,
        }),
    ))
}

#[utoipa::path(
    delete, path = "/api-keys/{id}", tag = "api-keys",
    params(("id" = String, Path, description = "Id de la API key")),
    responses(
        (status = 204, description = "Revocada"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn revoke_key(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    if id.is_empty() || id.len() > 64 {
        return Err(AppError::NotFound);
    }
    let mut tx = state.pool.begin().await?;
    let row: Option<(String, String, String, bool)> = sqlx::query_as(
        "SELECT user_id, name, prefix, revoked_at IS NOT NULL FROM api_keys
         WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(&id)
    .bind(&p.org_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((owner_id, name, prefix, already)) = row else {
        return Err(AppError::NotFound);
    };
    let res = Resource::ApiKey {
        org_id: p.org_id.clone(),
        owner_id: owner_id.clone(),
    };
    // Sin scope `admin`, una API key ni siquiera "ve" claves (403); sin ser dueño ni ADMIN: 404.
    if owner_id != p.user_id && !p.is_admin() {
        return Err(AppError::NotFound);
    }
    can(&p, Action::Delete, &res)?;
    if !already {
        sqlx::query("UPDATE api_keys SET revoked_at = now() WHERE id = $1")
            .bind(&id)
            .execute(&mut *tx)
            .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "api_key",
                entity_id: &id,
                action: "revoked",
                before: Some(json!({ "name": name, "prefix": prefix, "userId": owner_id })),
                after: None,
                reason: None,
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
