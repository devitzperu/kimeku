//! Clientes: catálogo (lectura para usuarios internos, escritura solo ADMIN) y lista
//! de usuarios de cada cliente (solo lectura; la creación de usuarios está en `users`).

use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use kimeku_authz::{Action, Kind, Principal, Resource, can};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::auth::Auth;
use crate::domain::processes::diff::before_after;
use crate::domain::processes::{ApiJson, MAX_ID_LEN, optional_text, required_text, rfc3339};
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

pub const MAX_NAME: usize = 200;
pub const MAX_DESCRIPTION: usize = 2_000;
const ENTITY: &str = "client";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_clients, create_client))
        .routes(routes!(get_client, update_client, delete_client))
        .routes(routes!(list_client_users))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ClientView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub user_count: i64,
    pub process_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ClientList {
    pub items: Vec<ClientView>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ClientInput {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ClientUser {
    pub id: String,
    pub name: String,
    pub email: String,
    pub disabled: bool,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ClientUserList {
    pub items: Vec<ClientUser>,
}

fn client_kind(p: &Principal) -> Resource {
    Resource::Kind {
        org_id: p.org_id.clone(),
        kind: Kind::Client,
    }
}

macro_rules! client_select {
    () => {
        concat!(
            "SELECT c.id, c.name, c.description,
                (SELECT count(*) FROM users u WHERE u.client_id = c.id) AS user_count,
                (SELECT count(*) FROM process_clients pc WHERE pc.client_id = c.id) AS process_count, ",
            rfc3339!("c.created_at"),
            " AS created_at, ",
            rfc3339!("c.updated_at"),
            " AS updated_at FROM clients c"
        )
    };
}

async fn load_client(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
) -> Result<ClientView, AppError> {
    if id.len() > MAX_ID_LEN {
        return Err(AppError::NotFound);
    }
    sqlx::query_as(concat!(
        client_select!(),
        " WHERE c.id = $1 AND c.org_id = $2"
    ))
    .bind(id)
    .bind(org_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(AppError::NotFound)
}

fn client_json(c: &ClientView) -> serde_json::Value {
    json!({ "name": c.name, "description": c.description })
}

fn clean(body: &ClientInput) -> Result<(String, Option<String>), AppError> {
    Ok((
        required_text(&body.name, "name", MAX_NAME)?,
        optional_text(body.description.as_deref(), "description", MAX_DESCRIPTION)?,
    ))
}

/// Clientes de la organización (usuarios internos).
#[utoipa::path(get, path = "/clients", tag = "clientes",
    responses((status = 200, body = ClientList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
async fn list_clients(State(state): State<AppState>, Auth(p): Auth) -> AppResult<Json<ClientList>> {
    can(&p, Action::Read, &client_kind(&p))?;
    let items = sqlx::query_as(concat!(
        client_select!(),
        " WHERE c.org_id = $1 ORDER BY c.name, c.id"
    ))
    .bind(&p.org_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(ClientList { items }))
}

/// Un cliente (usuarios internos).
#[utoipa::path(get, path = "/clients/{id}", tag = "clientes", params(("id" = String, Path)),
    responses((status = 200, body = ClientView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn get_client(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<ClientView>> {
    can(&p, Action::Read, &client_kind(&p))?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(load_client(&mut conn, &p.org_id, &id).await?))
}

/// Crea un cliente (ADMIN).
#[utoipa::path(post, path = "/clients", tag = "clientes", request_body = ClientInput,
    responses((status = 201, body = ClientView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
async fn create_client(
    State(state): State<AppState>,
    Auth(p): Auth,
    ApiJson(body): ApiJson<ClientInput>,
) -> AppResult<(StatusCode, Json<ClientView>)> {
    can(&p, Action::Create, &client_kind(&p))?;
    let (name, description) = clean(&body)?;
    let mut tx = state.pool.begin().await?;
    let id: String = sqlx::query_scalar(
        "INSERT INTO clients (org_id, name, description, created_by) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&name)
    .bind(&description)
    .bind(&p.user_id)
    .fetch_one(&mut *tx)
    .await?;
    let client = load_client(&mut tx, &p.org_id, &id).await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(client_json(&client)),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(client)))
}

/// Edita un cliente (ADMIN).
#[utoipa::path(put, path = "/clients/{id}", tag = "clientes", params(("id" = String, Path)), request_body = ClientInput,
    responses((status = 200, body = ClientView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn update_client(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<ClientInput>,
) -> AppResult<Json<ClientView>> {
    can(&p, Action::Update, &client_kind(&p))?;
    let (name, description) = clean(&body)?;
    let mut tx = state.pool.begin().await?;
    let before = load_client(&mut tx, &p.org_id, &id).await?;
    sqlx::query("UPDATE clients SET name = $3, description = $4 WHERE id = $1 AND org_id = $2")
        .bind(&id)
        .bind(&p.org_id)
        .bind(&name)
        .bind(&description)
        .execute(&mut *tx)
        .await?;
    let after = load_client(&mut tx, &p.org_id, &id).await?;
    let (b, a) = before_after(&client_json(&before), &client_json(&after));
    if b.as_object().is_some_and(|m| !m.is_empty()) {
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: ENTITY,
                entity_id: &id,
                action: "updated",
                before: Some(b),
                after: Some(a),
                reason: None,
            },
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(after))
}

/// Borra un cliente (ADMIN). No se puede si tiene usuarios o actividades asociadas.
#[utoipa::path(delete, path = "/clients/{id}", tag = "clientes", params(("id" = String, Path)),
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn delete_client(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    can(&p, Action::Delete, &client_kind(&p))?;
    let mut tx = state.pool.begin().await?;
    let client = load_client(&mut tx, &p.org_id, &id).await?;
    let (users, todos, invitations): (i64, i64, i64) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM users WHERE client_id = $1),
                (SELECT count(*) FROM todos WHERE client_id = $1),
                (SELECT count(*) FROM invitations WHERE client_id = $1 AND accepted_at IS NULL)",
    )
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    if users > 0 || todos > 0 || invitations > 0 {
        return Err(AppError::Conflict(format!(
            "el cliente tiene {users} usuario(s), {todos} actividad(es) y {invitations} invitación(es) pendientes; quítalos primero"
        )));
    }
    let processes: Vec<String> = sqlx::query_scalar(
        "SELECT process_id FROM process_clients WHERE client_id = $1 ORDER BY process_id",
    )
    .bind(&id)
    .fetch_all(&mut *tx)
    .await?;
    let mut before = client_json(&client);
    before["processIds"] = json!(processes);
    sqlx::query("DELETE FROM clients WHERE id = $1 AND org_id = $2")
        .bind(&id)
        .bind(&p.org_id)
        .execute(&mut *tx)
        .await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "deleted",
            before: Some(before),
            after: None,
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Usuarios de un cliente (usuarios internos; solo lectura).
#[utoipa::path(get, path = "/clients/{id}/users", tag = "clientes", params(("id" = String, Path)),
    responses((status = 200, body = ClientUserList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn list_client_users(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<ClientUserList>> {
    can(&p, Action::Read, &client_kind(&p))?;
    let mut conn = state.pool.acquire().await?;
    load_client(&mut conn, &p.org_id, &id).await?;
    let items = sqlx::query_as(concat!(
        "SELECT id, name, email::text AS email, disabled_at IS NOT NULL AS disabled, ",
        rfc3339!("created_at"),
        " AS created_at FROM users WHERE client_id = $1 AND org_id = $2 ORDER BY name, id"
    ))
    .bind(&id)
    .bind(&p.org_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(ClientUserList { items }))
}
