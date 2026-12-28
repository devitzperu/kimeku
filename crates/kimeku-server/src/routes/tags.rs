//! Etiquetas: lectura para usuarios internos, creación EDITOR+, edición y borrado ADMIN.
//! Nombre único por organización; color `#RRGGBB`.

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
use crate::domain::processes::{ApiJson, MAX_ID_LEN, required_text};
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

pub const MAX_NAME: usize = 50;
pub const DEFAULT_COLOR: &str = "#c2664a";
const ENTITY: &str = "tag";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_tags, create_tag))
        .routes(routes!(update_tag, delete_tag))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TagView {
    pub id: String,
    pub name: String,
    pub color: String,
    pub process_count: i64,
    pub todo_count: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct TagList {
    pub items: Vec<TagView>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TagInput {
    pub name: String,
    /// `#RRGGBB` (por defecto `#c2664a`).
    pub color: Option<String>,
}

fn tag_kind(p: &Principal) -> Resource {
    Resource::Kind {
        org_id: p.org_id.clone(),
        kind: Kind::Tag,
    }
}

const TAG_SELECT: &str = "SELECT t.id, t.name, t.color,
        (SELECT count(*) FROM process_tags pt WHERE pt.tag_id = t.id) AS process_count,
        (SELECT count(*) FROM todo_tags tt WHERE tt.tag_id = t.id) AS todo_count
     FROM tags t";

async fn load_tag(conn: &mut PgConnection, org_id: &str, id: &str) -> Result<TagView, AppError> {
    if id.len() > MAX_ID_LEN {
        return Err(AppError::NotFound);
    }
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TAG_SELECT} WHERE t.id = $1 AND t.org_id = $2"
    )))
    .bind(id)
    .bind(org_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(AppError::NotFound)
}

pub fn valid_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

fn clean(body: &TagInput) -> Result<(String, String), AppError> {
    let name = required_text(&body.name, "name", MAX_NAME)?;
    let color = body
        .color
        .as_deref()
        .map(str::trim)
        .unwrap_or(DEFAULT_COLOR)
        .to_ascii_lowercase();
    if !valid_color(&color) {
        return Err(AppError::bad_request("color: formato #RRGGBB"));
    }
    Ok((name, color))
}

fn tag_json(t: &TagView) -> serde_json::Value {
    json!({ "name": t.name, "color": t.color })
}

async fn name_taken(
    conn: &mut PgConnection,
    org_id: &str,
    name: &str,
    except: Option<&str>,
) -> Result<bool, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM tags WHERE org_id = $1 AND lower(name) = lower($2) AND id IS DISTINCT FROM $3)",
    )
    .bind(org_id)
    .bind(name)
    .bind(except)
    .fetch_one(&mut *conn)
    .await?)
}

/// Etiquetas de la organización (usuarios internos).
#[utoipa::path(get, path = "/tags", tag = "tags",
    responses((status = 200, body = TagList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
async fn list_tags(State(state): State<AppState>, Auth(p): Auth) -> AppResult<Json<TagList>> {
    can(&p, Action::Read, &tag_kind(&p))?;
    let items = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{TAG_SELECT} WHERE t.org_id = $1 ORDER BY lower(t.name), t.id"
    )))
    .bind(&p.org_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(TagList { items }))
}

/// Crea una etiqueta (EDITOR+).
#[utoipa::path(post, path = "/tags", tag = "tags", request_body = TagInput,
    responses((status = 201, body = TagView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn create_tag(
    State(state): State<AppState>,
    Auth(p): Auth,
    ApiJson(body): ApiJson<TagInput>,
) -> AppResult<(StatusCode, Json<TagView>)> {
    can(&p, Action::Create, &tag_kind(&p))?;
    let (name, color) = clean(&body)?;
    let mut tx = state.pool.begin().await?;
    if name_taken(&mut tx, &p.org_id, &name, None).await? {
        return Err(AppError::Conflict(
            "ya existe una etiqueta con ese nombre".into(),
        ));
    }
    let id: String = sqlx::query_scalar(
        "INSERT INTO tags (org_id, name, color) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&name)
    .bind(&color)
    .fetch_one(&mut *tx)
    .await?;
    let tag = load_tag(&mut tx, &p.org_id, &id).await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(tag_json(&tag)),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(tag)))
}

/// Edita una etiqueta (ADMIN).
#[utoipa::path(put, path = "/tags/{id}", tag = "tags", params(("id" = String, Path)), request_body = TagInput,
    responses((status = 200, body = TagView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn update_tag(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<TagInput>,
) -> AppResult<Json<TagView>> {
    can(&p, Action::Update, &tag_kind(&p))?;
    let (name, color) = clean(&body)?;
    let mut tx = state.pool.begin().await?;
    let before = load_tag(&mut tx, &p.org_id, &id).await?;
    if name_taken(&mut tx, &p.org_id, &name, Some(&id)).await? {
        return Err(AppError::Conflict(
            "ya existe una etiqueta con ese nombre".into(),
        ));
    }
    sqlx::query("UPDATE tags SET name = $3, color = $4 WHERE id = $1 AND org_id = $2")
        .bind(&id)
        .bind(&p.org_id)
        .bind(&name)
        .bind(&color)
        .execute(&mut *tx)
        .await?;
    let after = load_tag(&mut tx, &p.org_id, &id).await?;
    let (b, a) = before_after(&tag_json(&before), &tag_json(&after));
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

/// Borra una etiqueta (ADMIN). No se puede si está en uso.
#[utoipa::path(delete, path = "/tags/{id}", tag = "tags", params(("id" = String, Path)),
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn delete_tag(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    can(&p, Action::Delete, &tag_kind(&p))?;
    let mut tx = state.pool.begin().await?;
    let tag = load_tag(&mut tx, &p.org_id, &id).await?;
    if tag.process_count > 0 || tag.todo_count > 0 {
        return Err(AppError::Conflict(format!(
            "etiqueta en uso por {} proceso(s) y {} actividad(es); quítala de esos elementos primero",
            tag.process_count, tag.todo_count
        )));
    }
    sqlx::query("DELETE FROM tags WHERE id = $1 AND org_id = $2")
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
            before: Some(tag_json(&tag)),
            after: None,
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
