//! Usuarios e invitaciones.
//!
//! - `GET /users`, `GET /users/{id}`: usuarios internos (los `CLIENT` solo se ven a sí mismos).
//! - `PATCH /users/{id}`: nombre (el propio usuario o un ADMIN); rol, cliente y
//!   desactivación (solo ADMIN). Nunca se deja la organización sin un ADMIN activo.
//! - `DELETE /users/{id}`: solo ADMIN, nunca a sí mismo ni al último ADMIN activo.
//! - Invitaciones (solo ADMIN): crear (devuelve la URL con el token una sola vez), listar, revocar.
//!   Una invitación solo vale mientras quien la creó siga siendo ADMIN activo: al quitarle
//!   el rol ADMIN, desactivarlo o eliminarlo se borran sus invitaciones pendientes (misma
//!   transacción, con trazabilidad), y al aceptar se vuelve a comprobar.
//! - Al desactivar un usuario o pasarlo a `CLIENT` se borran sus suscripciones push.
//!
//! La pertenencia a áreas la gestiona el módulo de áreas.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use kimeku_authz::{Action, Kind, Principal, Resource, Role, can};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::auth::{Auth, invitation, rfc3339, session};
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_users))
        .routes(routes!(get_user, update_user, delete_user))
        .routes(routes!(list_invitations, create_invitation))
        .routes(routes!(revoke_invitation))
}

// ───────────────────────── Validación compartida (también la usa `routes::auth`) ─────────────────────────

pub(crate) const MAX_NAME_CHARS: usize = 120;
pub(crate) const MAX_EMAIL_LEN: usize = 254;
/// Longitud máxima de una contraseña (bytes). Evita trabajo excesivo al calcular hashes.
pub(crate) const MAX_PASSWORD_BYTES: usize = 256;
const MAX_ID_LEN: usize = 64;

pub(crate) fn validate_name(raw: &str) -> AppResult<String> {
    let name = raw.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME_CHARS {
        return Err(AppError::bad_request(format!(
            "el nombre debe tener entre 1 y {MAX_NAME_CHARS} caracteres"
        )));
    }
    if name.chars().any(char::is_control) {
        return Err(AppError::bad_request(
            "el nombre contiene caracteres no válidos",
        ));
    }
    Ok(name.to_owned())
}

/// Normaliza (recorta, minúsculas) y valida un email.
pub(crate) fn normalize_email(raw: &str) -> AppResult<String> {
    let email = raw.trim().to_lowercase();
    let valid = email.len() <= MAX_EMAIL_LEN
        && !email.chars().any(|c| c.is_whitespace() || c.is_control())
        && match email.split_once('@') {
            Some((local, domain)) => {
                !local.is_empty() && !domain.is_empty() && !domain.contains('@')
            }
            None => false,
        };
    if !valid {
        return Err(AppError::bad_request("email no válido"));
    }
    Ok(email)
}

pub(crate) fn validate_new_password(pw: &str) -> AppResult<()> {
    let min = kimeku_core::password::MIN_PASSWORD_LEN;
    if pw.chars().count() < min {
        return Err(AppError::bad_request(format!(
            "la contraseña debe tener al menos {min} caracteres"
        )));
    }
    if pw.len() > MAX_PASSWORD_BYTES {
        return Err(AppError::bad_request("la contraseña es demasiado larga"));
    }
    Ok(())
}

/// Calcula el hash Argon2id fuera del hilo async, limitado por el semáforo global de
/// contraseñas (503 con `Retry-After` si está saturado).
pub(crate) async fn hash_password_blocking(pw: String) -> AppResult<String> {
    Ok(kimeku_core::password::hash_password_async(pw).await?)
}

/// Borra las invitaciones pendientes creadas por `inviter_id` (dentro de la transacción
/// del cambio que le quita la capacidad de invitar) y lo registra en la trazabilidad.
pub(crate) async fn drop_pending_invitations_by(
    conn: &mut PgConnection,
    actor: &Principal,
    inviter_id: &str,
    reason: &str,
) -> AppResult<usize> {
    let rows: Vec<(String, String, String)> = sqlx::query_as(
        "DELETE FROM invitations
         WHERE org_id = $1 AND invited_by = $2 AND accepted_at IS NULL
         RETURNING id, email::text, role",
    )
    .bind(&actor.org_id)
    .bind(inviter_id)
    .fetch_all(&mut *conn)
    .await?;
    for (id, email, role) in &rows {
        activity::record(
            conn,
            actor,
            Entry {
                entity_type: "invitation",
                entity_id: id,
                action: "revoked",
                before: Some(json!({ "email": email, "role": role, "invitedBy": inviter_id })),
                after: None,
                reason: Some(reason),
            },
        )
        .await?;
    }
    Ok(rows.len())
}

/// Borra las suscripciones push de un usuario (desactivado o pasado a `CLIENT`).
async fn drop_push_subscriptions(conn: &mut PgConnection, user_id: &str) -> AppResult<u64> {
    let r = sqlx::query("DELETE FROM push_subscriptions WHERE user_id = $1")
        .bind(user_id)
        .execute(&mut *conn)
        .await?;
    Ok(r.rows_affected())
}

fn parse_role(s: &str) -> AppResult<Role> {
    Role::parse(s).ok_or_else(|| AppError::bad_request("rol no válido"))
}

fn check_id(id: &str) -> AppResult<()> {
    if id.is_empty() || id.len() > MAX_ID_LEN {
        return Err(AppError::NotFound);
    }
    Ok(())
}

/// Comprueba que el cliente exista en la organización.
async fn ensure_client(conn: &mut PgConnection, org_id: &str, client_id: &str) -> AppResult<()> {
    if client_id.is_empty() || client_id.len() > MAX_ID_LEN {
        return Err(AppError::bad_request("cliente no válido"));
    }
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM clients WHERE id = $1 AND org_id = $2")
            .bind(client_id)
            .bind(org_id)
            .fetch_optional(&mut *conn)
            .await?;
    if exists.is_none() {
        return Err(AppError::bad_request("cliente no válido"));
    }
    Ok(())
}

// ───────────────────────── Tipos ─────────────────────────

/// Rol de un usuario (ver `kimeku_authz::Role`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum UserRole {
    Admin,
    Editor,
    Viewer,
    Client,
}

/// Estado de una invitación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum InvitationStatus {
    Pending,
    Accepted,
    Expired,
}

/// Usuario tal como lo expone la API (sin secretos).
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct UserView {
    pub id: String,
    pub name: String,
    pub email: String,
    #[schema(value_type = UserRole)]
    pub role: String,
    pub client_id: Option<String>,
    /// Cuenta de servicio (sin login; solo API keys).
    pub is_service: bool,
    pub area_ids: Vec<String>,
    pub disabled_at: Option<String>,
    pub last_login_at: Option<String>,
    pub created_at: String,
}

const USER_VIEW_COLUMNS: &str = concat!(
    "u.id, u.name, u.email::text AS email, u.role, u.client_id, u.is_service,
     COALESCE((SELECT array_agg(m.area_id ORDER BY m.area_id) FROM area_members m WHERE m.user_id = u.id), '{}') AS area_ids, ",
    rfc3339!("u.disabled_at"),
    " AS disabled_at, ",
    rfc3339!("u.last_login_at"),
    " AS last_login_at, ",
    rfc3339!("u.created_at"),
    " AS created_at"
);

pub(crate) async fn fetch_user_view(
    conn: &mut PgConnection,
    org_id: &str,
    user_id: &str,
) -> AppResult<UserView> {
    let sql = format!("SELECT {USER_VIEW_COLUMNS} FROM users u WHERE u.id = $1 AND u.org_id = $2");
    sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(user_id)
        .bind(org_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(AppError::NotFound)
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ListUsersQuery {
    /// Máximo de resultados (por defecto 50, máximo 200).
    pub limit: Option<i64>,
    /// `nextCursor` de la página anterior.
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UserPage {
    pub items: Vec<UserView>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateUserRequest {
    pub name: Option<String>,
    /// Solo ADMIN.
    #[schema(value_type = Option<UserRole>)]
    pub role: Option<String>,
    /// Solo ADMIN. Obligatorio si el rol resultante es `CLIENT`; se ignora en otro caso.
    pub client_id: Option<String>,
    /// Solo ADMIN. `true` desactiva la cuenta (y cierra sus sesiones).
    pub disabled: Option<bool>,
}

#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct InvitationView {
    pub id: String,
    pub email: String,
    #[schema(value_type = UserRole)]
    pub role: String,
    pub client_id: Option<String>,
    pub invited_by: Option<String>,
    #[schema(value_type = InvitationStatus)]
    pub status: String,
    pub expires_at: String,
    pub accepted_at: Option<String>,
    pub created_at: String,
}

const INVITATION_VIEW_COLUMNS: &str = concat!(
    "i.id, i.email::text AS email, i.role, i.client_id, i.invited_by,
     CASE WHEN i.accepted_at IS NOT NULL THEN 'accepted'
          WHEN i.expires_at <= now() THEN 'expired' ELSE 'pending' END AS status, ",
    rfc3339!("i.expires_at"),
    " AS expires_at, ",
    rfc3339!("i.accepted_at"),
    " AS accepted_at, ",
    rfc3339!("i.created_at"),
    " AS created_at"
);

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateInvitationRequest {
    pub email: String,
    #[schema(value_type = UserRole)]
    pub role: String,
    /// Obligatorio si `role = CLIENT`.
    pub client_id: Option<String>,
    /// Validez en horas (por defecto 72, máximo 720).
    pub expires_in_hours: Option<i64>,
}

/// Invitación recién creada. `token` y `url` se muestran UNA sola vez.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CreatedInvitation {
    pub invitation: InvitationView,
    pub token: String,
    /// `{public_url}/invite/{token}`
    pub url: String,
}

// ───────────────────────── Usuarios ─────────────────────────

#[utoipa::path(
    get, path = "/users", tag = "usuarios",
    params(ListUsersQuery),
    responses(
        (status = 200, body = UserPage),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn list_users(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ListUsersQuery>,
) -> AppResult<Json<UserPage>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::User,
        },
    )?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    if q.cursor.as_ref().is_some_and(|c| c.len() > MAX_ID_LEN) {
        return Err(AppError::bad_request("cursor no válido"));
    }
    let sql = format!(
        "SELECT {USER_VIEW_COLUMNS} FROM users u
         WHERE u.org_id = $1
           AND ($2::text IS NULL OR (u.created_at, u.id) >
                (SELECT c.created_at, c.id FROM users c WHERE c.id = $2 AND c.org_id = $1))
         ORDER BY u.created_at, u.id
         LIMIT $3"
    );
    let mut items: Vec<UserView> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&p.org_id)
        .bind(&q.cursor)
        .bind(limit + 1)
        .fetch_all(&state.pool)
        .await?;
    let next_cursor = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|u| u.id.clone())
    } else {
        None
    };
    Ok(Json(UserPage { items, next_cursor }))
}

#[utoipa::path(
    get, path = "/users/{id}", tag = "usuarios",
    params(("id" = String, Path, description = "Id del usuario")),
    responses(
        (status = 200, body = UserView),
        (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn get_user(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<UserView>> {
    check_id(&id)?;
    let res = Resource::User {
        org_id: p.org_id.clone(),
        user_id: id.clone(),
    };
    // No visible = 404 (no revela si existe).
    can(&p, Action::Read, &res).map_err(|_| AppError::NotFound)?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(fetch_user_view(&mut conn, &p.org_id, &id).await?))
}

type TargetRow = (String, String, Option<String>, bool, bool);

/// Bloquea las filas de los demás ADMIN activos y falla si no queda ninguno.
async fn ensure_other_active_admin(
    conn: &mut PgConnection,
    org_id: &str,
    except_user: &str,
) -> AppResult<()> {
    let others: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM users
         WHERE org_id = $1 AND role = 'ADMIN' AND disabled_at IS NULL AND NOT is_service AND id <> $2
         FOR UPDATE",
    )
    .bind(org_id)
    .bind(except_user)
    .fetch_all(&mut *conn)
    .await?;
    if others.is_empty() {
        return Err(AppError::Conflict(
            "la organización debe conservar al menos un administrador activo".into(),
        ));
    }
    Ok(())
}

#[utoipa::path(
    patch, path = "/users/{id}", tag = "usuarios",
    params(("id" = String, Path, description = "Id del usuario")),
    request_body = UpdateUserRequest,
    responses(
        (status = 200, body = UserView),
        (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "Dejaría la organización sin administradores", body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn update_user(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Json(req): Json<UpdateUserRequest>,
) -> AppResult<Json<UserView>> {
    check_id(&id)?;
    let res = Resource::User {
        org_id: p.org_id.clone(),
        user_id: id.clone(),
    };
    can(&p, Action::Read, &res).map_err(|_| AppError::NotFound)?;
    let admin_change = req.role.is_some() || req.client_id.is_some() || req.disabled.is_some();
    if req.name.is_some() {
        can(&p, Action::Update, &res)?;
    }
    if admin_change {
        can(&p, Action::Manage, &res)?;
    }
    let new_name = req.name.as_deref().map(validate_name).transpose()?;
    let req_role = req.role.as_deref().map(parse_role).transpose()?;

    let mut tx = state.pool.begin().await?;
    let row: Option<TargetRow> = sqlx::query_as(
        "SELECT name, role, client_id, disabled_at IS NOT NULL, is_service
         FROM users WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(&id)
    .bind(&p.org_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((cur_name, cur_role, cur_client, cur_disabled, _is_service)) = row else {
        return Err(AppError::NotFound);
    };
    let cur_role = parse_role(&cur_role)
        .map_err(|_| AppError::Internal(anyhow::anyhow!("rol desconocido en BD")))?;

    let new_role = req_role.unwrap_or(cur_role);
    let new_client = if new_role == Role::Client {
        let c = req
            .client_id
            .clone()
            .or(cur_client.clone())
            .ok_or_else(|| AppError::bad_request("clientId es obligatorio para el rol CLIENT"))?;
        ensure_client(&mut tx, &p.org_id, &c).await?;
        Some(c)
    } else {
        None
    };
    let new_disabled = req.disabled.unwrap_or(cur_disabled);
    if new_disabled && !cur_disabled && id == p.user_id {
        return Err(AppError::bad_request(
            "no puedes desactivar tu propia cuenta",
        ));
    }
    if cur_role == Role::Admin && !cur_disabled && (new_role != Role::Admin || new_disabled) {
        ensure_other_active_admin(&mut tx, &p.org_id, &id).await?;
    }
    let final_name = new_name.unwrap_or_else(|| cur_name.clone());

    sqlx::query(
        "UPDATE users SET name = $2, role = $3, client_id = $4,
           disabled_at = CASE WHEN $5 THEN COALESCE(disabled_at, now()) ELSE NULL END
         WHERE id = $1",
    )
    .bind(&id)
    .bind(&final_name)
    .bind(new_role.as_str())
    .bind(&new_client)
    .bind(new_disabled)
    .execute(&mut *tx)
    .await?;
    if new_disabled && !cur_disabled {
        session::revoke_others(&mut tx, &id, None).await?;
    }
    // Quien deja de ser ADMIN activo ya no puede invitar: sus invitaciones pendientes caen.
    let was_active_admin = cur_role == Role::Admin && !cur_disabled;
    let is_active_admin = new_role == Role::Admin && !new_disabled;
    if was_active_admin && !is_active_admin {
        let reason = if new_disabled {
            "inviter_disabled"
        } else {
            "inviter_demoted"
        };
        drop_pending_invitations_by(&mut tx, &p, &id, reason).await?;
    }
    // Las notificaciones push pueden revelar datos internos: fuera al desactivar o pasar a CLIENT.
    if (new_disabled && !cur_disabled) || (new_role == Role::Client && cur_role != Role::Client) {
        drop_push_subscriptions(&mut tx, &id).await?;
    }
    let before = json!({
        "name": cur_name, "role": cur_role.as_str(), "clientId": cur_client, "disabled": cur_disabled,
    });
    let after = json!({
        "name": final_name, "role": new_role.as_str(), "clientId": new_client, "disabled": new_disabled,
    });
    if before != after {
        let action = match (cur_disabled, new_disabled) {
            (false, true) => "disabled",
            (true, false) => "enabled",
            _ if cur_role != new_role => "role_changed",
            _ => "updated",
        };
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "user",
                entity_id: &id,
                action,
                before: Some(before),
                after: Some(after),
                reason: None,
            },
        )
        .await?;
    }
    let view = fetch_user_view(&mut tx, &p.org_id, &id).await?;
    tx.commit().await?;
    Ok(Json(view))
}

#[utoipa::path(
    delete, path = "/users/{id}", tag = "usuarios",
    params(("id" = String, Path, description = "Id del usuario")),
    responses(
        (status = 204, description = "Eliminado"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "Último administrador activo", body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn delete_user(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    check_id(&id)?;
    let res = Resource::User {
        org_id: p.org_id.clone(),
        user_id: id.clone(),
    };
    can(&p, Action::Read, &res).map_err(|_| AppError::NotFound)?;
    can(&p, Action::Delete, &res)?;
    let mut tx = state.pool.begin().await?;
    let row: Option<TargetRow> = sqlx::query_as(
        "SELECT name, role, client_id, disabled_at IS NOT NULL, is_service
         FROM users WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(&id)
    .bind(&p.org_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((name, role, client_id, disabled, is_service)) = row else {
        return Err(AppError::NotFound);
    };
    if role == "ADMIN" && !disabled && !is_service {
        ensure_other_active_admin(&mut tx, &p.org_id, &id).await?;
    }
    let email: String = sqlx::query_scalar("SELECT email::text FROM users WHERE id = $1")
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    // Sin esto, `invited_by` quedaría a NULL (ON DELETE SET NULL) con la invitación viva.
    drop_pending_invitations_by(&mut tx, &p, &id, "inviter_deleted").await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "user",
            entity_id: &id,
            action: "deleted",
            before: Some(json!({
                "name": name, "email": email, "role": role, "clientId": client_id,
                "disabled": disabled, "isService": is_service,
            })),
            after: None,
            reason: None,
        },
    )
    .await?;
    sqlx::query("DELETE FROM users WHERE id = $1 AND org_id = $2")
        .bind(&id)
        .bind(&p.org_id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────── Invitaciones ─────────────────────────

fn require_user_admin(p: &Principal) -> AppResult<()> {
    can(
        p,
        Action::Manage,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::User,
        },
    )?;
    Ok(())
}

#[utoipa::path(
    get, path = "/users/invitations", tag = "usuarios",
    responses(
        (status = 200, body = [InvitationView]),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn list_invitations(
    State(state): State<AppState>,
    Auth(p): Auth,
) -> AppResult<Json<Vec<InvitationView>>> {
    require_user_admin(&p)?;
    let sql = format!(
        "SELECT {INVITATION_VIEW_COLUMNS} FROM invitations i
         WHERE i.org_id = $1 ORDER BY i.created_at DESC LIMIT 500"
    );
    let rows: Vec<InvitationView> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&p.org_id)
        .fetch_all(&state.pool)
        .await?;
    Ok(Json(rows))
}

#[utoipa::path(
    post, path = "/users/invitations", tag = "usuarios",
    request_body = CreateInvitationRequest,
    responses(
        (status = 201, description = "Creada; el token y la URL se muestran una sola vez", body = CreatedInvitation),
        (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 409, description = "Ya existe un usuario con ese email", body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn create_invitation(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(req): Json<CreateInvitationRequest>,
) -> AppResult<(StatusCode, Json<CreatedInvitation>)> {
    can(
        &p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::User,
        },
    )?;
    require_user_admin(&p)?;
    let email = normalize_email(&req.email)?;
    let role = parse_role(&req.role)?;
    let ttl = req
        .expires_in_hours
        .unwrap_or(invitation::DEFAULT_TTL_HOURS);
    if !(1..=invitation::MAX_TTL_HOURS).contains(&ttl) {
        return Err(AppError::bad_request(format!(
            "expiresInHours debe estar entre 1 y {}",
            invitation::MAX_TTL_HOURS
        )));
    }

    let mut tx = state.pool.begin().await?;
    let client_id = if role == Role::Client {
        let c = req
            .client_id
            .clone()
            .ok_or_else(|| AppError::bad_request("clientId es obligatorio para el rol CLIENT"))?;
        ensure_client(&mut tx, &p.org_id, &c).await?;
        Some(c)
    } else {
        None
    };
    let exists: Option<i32> =
        sqlx::query_scalar("SELECT 1 FROM users WHERE org_id = $1 AND email = $2::citext")
            .bind(&p.org_id)
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await?;
    if exists.is_some() {
        return Err(AppError::Conflict(
            "ya existe un usuario con ese email".into(),
        ));
    }
    // Una sola invitación pendiente por email: la nueva reemplaza a las anteriores.
    let replaced: Vec<String> = sqlx::query_scalar(
        "DELETE FROM invitations WHERE org_id = $1 AND email = $2::citext AND accepted_at IS NULL
         RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&email)
    .fetch_all(&mut *tx)
    .await?;

    let token = invitation::new_token();
    let id: String = sqlx::query_scalar(
        "INSERT INTO invitations (org_id, email, role, client_id, token_hash, invited_by, expires_at)
         VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(hours => $7::int))
         RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&email)
    .bind(role.as_str())
    .bind(&client_id)
    .bind(invitation::hash_token(&token))
    .bind(&p.user_id)
    .bind(ttl as i32)
    .fetch_one(&mut *tx)
    .await?;
    let sql = format!("SELECT {INVITATION_VIEW_COLUMNS} FROM invitations i WHERE i.id = $1");
    let view: InvitationView = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&id)
        .fetch_one(&mut *tx)
        .await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "invitation",
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(json!({
                "email": email, "role": role.as_str(), "clientId": client_id,
                "expiresAt": view.expires_at, "replaces": replaced,
            })),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    let url = invitation::url(&state.config.public_url, &token);
    Ok((
        StatusCode::CREATED,
        Json(CreatedInvitation {
            invitation: view,
            token,
            url,
        }),
    ))
}

#[utoipa::path(
    delete, path = "/users/invitations/{id}", tag = "usuarios",
    params(("id" = String, Path, description = "Id de la invitación")),
    responses(
        (status = 204, description = "Revocada"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, description = "Ya fue aceptada", body = ErrorBody),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn revoke_invitation(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    check_id(&id)?;
    require_user_admin(&p)?;
    let mut tx = state.pool.begin().await?;
    let row: Option<(String, String, bool)> = sqlx::query_as(
        "SELECT email::text, role, accepted_at IS NOT NULL FROM invitations
         WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(&id)
    .bind(&p.org_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((email, role, accepted)) = row else {
        return Err(AppError::NotFound);
    };
    if accepted {
        return Err(AppError::Conflict("la invitación ya fue aceptada".into()));
    }
    sqlx::query("DELETE FROM invitations WHERE id = $1 AND org_id = $2")
        .bind(&id)
        .bind(&p.org_id)
        .execute(&mut *tx)
        .await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "invitation",
            entity_id: &id,
            action: "revoked",
            before: Some(json!({ "email": email, "role": role })),
            after: None,
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn email_validation() {
        assert_eq!(
            normalize_email("  Ana@Example.COM ").unwrap(),
            "ana@example.com"
        );
        for bad in ["", "sin-arroba", "@x", "a@", "a b@c.d", "a@b@c"] {
            assert!(normalize_email(bad).is_err(), "{bad}");
        }
        assert!(normalize_email(&format!("{}@x.io", "a".repeat(260))).is_err());
    }

    #[test]
    fn name_and_password_validation() {
        assert!(validate_name("  Ana ").is_ok());
        assert!(validate_name("   ").is_err());
        assert!(validate_name("a\u{0}b").is_err());
        assert!(validate_name(&"x".repeat(MAX_NAME_CHARS + 1)).is_err());
        assert!(validate_new_password("corta").is_err());
        assert!(validate_new_password("suficientemente-larga").is_ok());
        assert!(validate_new_password(&"x".repeat(MAX_PASSWORD_BYTES + 1)).is_err());
    }
}
