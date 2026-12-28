//! Áreas: catálogo (lectura para usuarios internos, escritura solo ADMIN) y miembros
//! (solo ADMIN). Las áreas limitan la visibilidad de los procesos que las tienen,
//! así que cada cambio (incluidos los de miembros) queda en `activity_log`.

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

pub const MAX_NAME: usize = 100;
pub const MAX_DESCRIPTION: usize = 2_000;
const ENTITY: &str = "area";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_areas, create_area))
        .routes(routes!(get_area, update_area, delete_area))
        .routes(routes!(list_members, add_member))
        .routes(routes!(remove_member))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AreaView {
    pub id: String,
    pub name: String,
    pub description: Option<String>,
    pub member_count: i64,
    pub process_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AreaList {
    pub items: Vec<AreaView>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AreaInput {
    pub name: String,
    pub description: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AreaMember {
    pub user_id: String,
    pub name: String,
    pub email: String,
    #[schema(value_type = crate::routes::users::UserRole)]
    pub role: String,
    pub added_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AreaMemberList {
    pub items: Vec<AreaMember>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AddMember {
    pub user_id: String,
}

fn area_kind(p: &Principal) -> Resource {
    Resource::Kind {
        org_id: p.org_id.clone(),
        kind: Kind::Area,
    }
}

macro_rules! area_select {
    () => {
        concat!(
            "SELECT a.id, a.name, a.description,
                (SELECT count(*) FROM area_members m WHERE m.area_id = a.id) AS member_count,
                (SELECT count(*) FROM process_areas pa WHERE pa.area_id = a.id) AS process_count, ",
            rfc3339!("a.created_at"),
            " AS created_at, ",
            rfc3339!("a.updated_at"),
            " AS updated_at FROM areas a"
        )
    };
}

async fn load_area(conn: &mut PgConnection, org_id: &str, id: &str) -> Result<AreaView, AppError> {
    if id.len() > MAX_ID_LEN {
        return Err(AppError::NotFound);
    }
    sqlx::query_as(concat!(
        area_select!(),
        " WHERE a.id = $1 AND a.org_id = $2"
    ))
    .bind(id)
    .bind(org_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(AppError::NotFound)
}

fn area_json(a: &AreaView) -> serde_json::Value {
    json!({ "name": a.name, "description": a.description })
}

fn clean(body: &AreaInput) -> Result<(String, Option<String>), AppError> {
    Ok((
        required_text(&body.name, "name", MAX_NAME)?,
        optional_text(body.description.as_deref(), "description", MAX_DESCRIPTION)?,
    ))
}

/// Áreas de la organización (usuarios internos).
#[utoipa::path(get, path = "/areas", tag = "areas",
    responses((status = 200, body = AreaList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
async fn list_areas(State(state): State<AppState>, Auth(p): Auth) -> AppResult<Json<AreaList>> {
    can(&p, Action::Read, &area_kind(&p))?;
    let items = sqlx::query_as(concat!(
        area_select!(),
        " WHERE a.org_id = $1 ORDER BY a.name, a.id"
    ))
    .bind(&p.org_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(AreaList { items }))
}

/// Un área (usuarios internos).
#[utoipa::path(get, path = "/areas/{id}", tag = "areas", params(("id" = String, Path)),
    responses((status = 200, body = AreaView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn get_area(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<AreaView>> {
    can(&p, Action::Read, &area_kind(&p))?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(load_area(&mut conn, &p.org_id, &id).await?))
}

/// Crea un área (ADMIN).
#[utoipa::path(post, path = "/areas", tag = "areas", request_body = AreaInput,
    responses((status = 201, body = AreaView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
async fn create_area(
    State(state): State<AppState>,
    Auth(p): Auth,
    ApiJson(body): ApiJson<AreaInput>,
) -> AppResult<(StatusCode, Json<AreaView>)> {
    can(&p, Action::Create, &area_kind(&p))?;
    let (name, description) = clean(&body)?;
    let mut tx = state.pool.begin().await?;
    let id: String = sqlx::query_scalar(
        "INSERT INTO areas (org_id, name, description, created_by) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&name)
    .bind(&description)
    .bind(&p.user_id)
    .fetch_one(&mut *tx)
    .await?;
    let area = load_area(&mut tx, &p.org_id, &id).await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(area_json(&area)),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(area)))
}

/// Edita un área (ADMIN).
#[utoipa::path(put, path = "/areas/{id}", tag = "areas", params(("id" = String, Path)), request_body = AreaInput,
    responses((status = 200, body = AreaView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn update_area(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<AreaInput>,
) -> AppResult<Json<AreaView>> {
    can(&p, Action::Update, &area_kind(&p))?;
    let (name, description) = clean(&body)?;
    let mut tx = state.pool.begin().await?;
    let before = load_area(&mut tx, &p.org_id, &id).await?;
    sqlx::query("UPDATE areas SET name = $3, description = $4 WHERE id = $1 AND org_id = $2")
        .bind(&id)
        .bind(&p.org_id)
        .bind(&name)
        .bind(&description)
        .execute(&mut *tx)
        .await?;
    let after = load_area(&mut tx, &p.org_id, &id).await?;
    let (b, a) = before_after(&area_json(&before), &area_json(&after));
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

/// Borra un área (ADMIN). Sus procesos dejan de estar limitados por ella.
#[utoipa::path(delete, path = "/areas/{id}", tag = "areas", params(("id" = String, Path)),
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn delete_area(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    can(&p, Action::Delete, &area_kind(&p))?;
    let mut tx = state.pool.begin().await?;
    let area = load_area(&mut tx, &p.org_id, &id).await?;
    let members: Vec<String> =
        sqlx::query_scalar("SELECT user_id FROM area_members WHERE area_id = $1 ORDER BY user_id")
            .bind(&id)
            .fetch_all(&mut *tx)
            .await?;
    let processes: Vec<String> = sqlx::query_scalar(
        "SELECT process_id FROM process_areas WHERE area_id = $1 ORDER BY process_id",
    )
    .bind(&id)
    .fetch_all(&mut *tx)
    .await?;
    let mut before = area_json(&area);
    before["memberIds"] = json!(members);
    before["processIds"] = json!(processes);
    sqlx::query("DELETE FROM areas WHERE id = $1 AND org_id = $2")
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

/// Miembros de un área (ADMIN).
#[utoipa::path(get, path = "/areas/{id}/members", tag = "areas", params(("id" = String, Path)),
    responses((status = 200, body = AreaMemberList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn list_members(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<AreaMemberList>> {
    can(&p, Action::Manage, &area_kind(&p))?;
    let mut conn = state.pool.acquire().await?;
    load_area(&mut conn, &p.org_id, &id).await?;
    let items = sqlx::query_as(concat!(
        "SELECT u.id AS user_id, u.name, u.email::text AS email, u.role, ",
        rfc3339!("m.created_at"),
        " AS added_at
         FROM area_members m JOIN users u ON u.id = m.user_id
         WHERE m.area_id = $1 AND u.org_id = $2 ORDER BY u.name, u.id"
    ))
    .bind(&id)
    .bind(&p.org_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(AreaMemberList { items }))
}

/// Agrega un miembro (ADMIN). Solo usuarios internos de la organización.
#[utoipa::path(post, path = "/areas/{id}/members", tag = "areas", params(("id" = String, Path)), request_body = AddMember,
    responses((status = 204), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn add_member(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<AddMember>,
) -> AppResult<StatusCode> {
    can(&p, Action::Manage, &area_kind(&p))?;
    let mut tx = state.pool.begin().await?;
    load_area(&mut tx, &p.org_id, &id).await?;
    let role: Option<String> =
        sqlx::query_scalar("SELECT role FROM users WHERE id = $1 AND org_id = $2")
            .bind(&body.user_id)
            .bind(&p.org_id)
            .fetch_optional(&mut *tx)
            .await?;
    match role.as_deref() {
        None => return Err(AppError::bad_request("userId: el usuario no existe")),
        Some("CLIENT") => {
            return Err(AppError::bad_request(
                "userId: un usuario cliente no puede pertenecer a un área",
            ));
        }
        _ => {}
    }
    let inserted = sqlx::query(
        "INSERT INTO area_members (area_id, user_id) VALUES ($1, $2) ON CONFLICT DO NOTHING",
    )
    .bind(&id)
    .bind(&body.user_id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if inserted == 0 {
        return Err(AppError::Conflict("el usuario ya pertenece al área".into()));
    }
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "member_added",
            before: None,
            after: Some(json!({ "userId": body.user_id })),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Quita un miembro (ADMIN).
#[utoipa::path(delete, path = "/areas/{id}/members/{user_id}", tag = "areas",
    params(("id" = String, Path), ("user_id" = String, Path)),
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn remove_member(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, user_id)): Path<(String, String)>,
) -> AppResult<StatusCode> {
    can(&p, Action::Manage, &area_kind(&p))?;
    let mut tx = state.pool.begin().await?;
    load_area(&mut tx, &p.org_id, &id).await?;
    let removed = sqlx::query("DELETE FROM area_members WHERE area_id = $1 AND user_id = $2")
        .bind(&id)
        .bind(&user_id)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if removed == 0 {
        return Err(AppError::NotFound);
    }
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "member_removed",
            before: Some(json!({ "userId": user_id })),
            after: None,
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
