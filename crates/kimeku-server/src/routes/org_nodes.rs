//! Organigrama: árbol de puestos (lectura para usuarios internos; escritura solo ADMIN).
//! Un usuario se vincula como máximo a un nodo. Los ciclos se impiden en la app y,
//! además, con el trigger `kimeku_org_nodes_no_cycle`. Cada cambio queda en `activity_log`.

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
pub const MAX_TITLE: usize = 200;
const ENTITY: &str = "org_node";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_nodes, create_node))
        .routes(routes!(list_subordinates))
        .routes(routes!(get_node, update_node, delete_node))
        .routes(routes!(move_node))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct OrgNodeView {
    pub id: String,
    pub name: String,
    /// Puesto o cargo.
    pub title: Option<String>,
    pub parent_id: Option<String>,
    pub position: i32,
    pub user_id: Option<String>,
    pub user_name: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct OrgNodeList {
    /// Lista plana ordenada por padre y posición (el árbol se arma con `parentId`).
    pub items: Vec<OrgNodeView>,
}

/// Usuario por debajo de quien consulta en el organigrama.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct Subordinate {
    pub user_id: String,
    pub name: String,
    pub email: String,
    #[schema(value_type = crate::routes::users::UserRole)]
    pub role: String,
    /// Puesto (título del nodo del organigrama).
    pub title: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct SubordinateList {
    /// Ordenados por nombre. Sin usuarios desactivados.
    pub items: Vec<Subordinate>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateOrgNode {
    pub name: String,
    pub title: Option<String>,
    pub parent_id: Option<String>,
    pub user_id: Option<String>,
}

/// Edición completa de los datos del nodo (`userId: null` desvincula al usuario).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateOrgNode {
    pub name: String,
    pub title: Option<String>,
    pub user_id: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MoveOrgNode {
    /// Nuevo padre (`null` = raíz).
    pub parent_id: Option<String>,
    /// Posición entre los hermanos (por defecto, al final).
    pub position: Option<i32>,
}

fn node_kind(p: &Principal) -> Resource {
    Resource::Kind {
        org_id: p.org_id.clone(),
        kind: Kind::OrgNode,
    }
}

macro_rules! node_select {
    () => {
        concat!(
            "SELECT n.id, n.name, n.title, n.parent_id, n.position, n.user_id, u.name AS user_name, ",
            rfc3339!("n.created_at"),
            " AS created_at, ",
            rfc3339!("n.updated_at"),
            " AS updated_at FROM org_nodes n LEFT JOIN users u ON u.id = n.user_id AND u.org_id = n.org_id"
        )
    };
}

fn cycle_error() -> AppError {
    AppError::bad_request(
        "movimiento no válido: crearía un ciclo en el organigrama (un nodo no puede quedar bajo sí mismo o un descendiente)",
    )
}

async fn load_node(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
) -> Result<OrgNodeView, AppError> {
    if id.len() > MAX_ID_LEN {
        return Err(AppError::NotFound);
    }
    sqlx::query_as(concat!(
        node_select!(),
        " WHERE n.id = $1 AND n.org_id = $2"
    ))
    .bind(id)
    .bind(org_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(AppError::NotFound)
}

fn node_json(n: &OrgNodeView) -> serde_json::Value {
    json!({
        "name": n.name,
        "title": n.title,
        "parentId": n.parent_id,
        "position": n.position,
        "userId": n.user_id,
    })
}

async fn lock_tree(conn: &mut PgConnection, org_id: &str) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('kimeku:org-tree:' || $1, 0))")
        .bind(org_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

async fn children(
    conn: &mut PgConnection,
    org_id: &str,
    parent_id: Option<&str>,
) -> Result<Vec<String>, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM org_nodes WHERE org_id = $1 AND parent_id IS NOT DISTINCT FROM $2
         ORDER BY position, created_at, id",
    )
    .bind(org_id)
    .bind(parent_id)
    .fetch_all(&mut *conn)
    .await?)
}

async fn write_positions(
    conn: &mut PgConnection,
    org_id: &str,
    ordered: &[String],
) -> Result<(), AppError> {
    let positions: Vec<i32> = (0..ordered.len() as i32).collect();
    sqlx::query(
        "UPDATE org_nodes n SET position = v.pos
         FROM unnest($1::text[], $2::int4[]) AS v(id, pos)
         WHERE n.id = v.id AND n.org_id = $3 AND n.position <> v.pos",
    )
    .bind(ordered)
    .bind(&positions)
    .bind(org_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Valida que el usuario exista, sea interno y no esté vinculado a otro nodo.
async fn check_user(
    conn: &mut PgConnection,
    org_id: &str,
    user_id: &str,
    except_node: Option<&str>,
) -> Result<(), AppError> {
    let role: Option<String> =
        sqlx::query_scalar("SELECT role FROM users WHERE id = $1 AND org_id = $2")
            .bind(user_id)
            .bind(org_id)
            .fetch_optional(&mut *conn)
            .await?;
    match role.as_deref() {
        None => return Err(AppError::bad_request("userId: el usuario no existe")),
        Some("CLIENT") => {
            return Err(AppError::bad_request(
                "userId: un usuario cliente no puede estar en el organigrama",
            ));
        }
        _ => {}
    }
    let taken: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM org_nodes WHERE user_id = $1 AND id IS DISTINCT FROM $2)",
    )
    .bind(user_id)
    .bind(except_node)
    .fetch_one(&mut *conn)
    .await?;
    if taken {
        return Err(AppError::Conflict(
            "el usuario ya está vinculado a otro nodo del organigrama".into(),
        ));
    }
    Ok(())
}

/// ¿`candidate` está en el subárbol de `id` (incluido)?
async fn in_subtree(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
    candidate: &str,
) -> Result<bool, AppError> {
    Ok(sqlx::query_scalar(
        "WITH RECURSIVE t(id, depth) AS (
             SELECT id, 0 FROM org_nodes WHERE id = $1 AND org_id = $2
             UNION ALL
             SELECT n.id, t.depth + 1 FROM org_nodes n JOIN t ON n.parent_id = t.id
             WHERE n.org_id = $2 AND t.depth < 1000
         ) SELECT EXISTS (SELECT 1 FROM t WHERE id = $3)",
    )
    .bind(id)
    .bind(org_id)
    .bind(candidate)
    .fetch_one(&mut *conn)
    .await?)
}

fn map_db(e: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(db) = &e {
        match db.code().as_deref() {
            Some("23514") => return cycle_error(),
            Some("23505") => {
                return AppError::Conflict(
                    "el usuario ya está vinculado a otro nodo del organigrama".into(),
                );
            }
            _ => {}
        }
    }
    e.into()
}

/// Organigrama completo (usuarios internos).
#[utoipa::path(get, path = "/org-nodes", tag = "organigrama",
    responses((status = 200, body = OrgNodeList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
async fn list_nodes(State(state): State<AppState>, Auth(p): Auth) -> AppResult<Json<OrgNodeList>> {
    can(&p, Action::Read, &node_kind(&p))?;
    let items = sqlx::query_as(concat!(
        node_select!(),
        " WHERE n.org_id = $1 ORDER BY n.parent_id NULLS FIRST, n.position, n.created_at, n.id"
    ))
    .bind(&p.org_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(OrgNodeList { items }))
}

/// Un nodo (usuarios internos).
/// Usuarios por debajo de quien consulta en el organigrama (recursivo, sin incluirse).
/// Vacío si no está en el organigrama.
#[utoipa::path(get, path = "/org-nodes/subordinates", tag = "organigrama",
    responses((status = 200, body = SubordinateList), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)))]
async fn list_subordinates(
    State(state): State<AppState>,
    Auth(p): Auth,
) -> AppResult<Json<SubordinateList>> {
    can(&p, Action::Read, &node_kind(&p))?;
    // `UNION` (no `UNION ALL`): termina aunque hubiera un ciclo.
    let items: Vec<Subordinate> = sqlx::query_as(
        "WITH RECURSIVE tree(id) AS (
             SELECT id FROM org_nodes WHERE org_id = $1 AND user_id = $2
             UNION
             SELECT n.id FROM org_nodes n JOIN tree t ON n.parent_id = t.id WHERE n.org_id = $1
         )
         SELECT DISTINCT ON (u.name, u.id) u.id AS user_id, u.name, u.email::text AS email, u.role, n.title
         FROM tree t
         JOIN org_nodes n ON n.id = t.id AND n.org_id = $1
         JOIN users u ON u.id = n.user_id AND u.org_id = $1
         WHERE u.id <> $2 AND u.disabled_at IS NULL
         ORDER BY u.name, u.id
         LIMIT 1000",
    )
    .bind(&p.org_id)
    .bind(&p.user_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(SubordinateList { items }))
}

#[utoipa::path(get, path = "/org-nodes/{id}", tag = "organigrama", params(("id" = String, Path)),
    responses((status = 200, body = OrgNodeView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn get_node(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<OrgNodeView>> {
    can(&p, Action::Read, &node_kind(&p))?;
    let mut conn = state.pool.acquire().await?;
    Ok(Json(load_node(&mut conn, &p.org_id, &id).await?))
}

/// Crea un nodo (ADMIN), al final de los hijos de su padre.
#[utoipa::path(post, path = "/org-nodes", tag = "organigrama", request_body = CreateOrgNode,
    responses((status = 201, body = OrgNodeView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn create_node(
    State(state): State<AppState>,
    Auth(p): Auth,
    ApiJson(body): ApiJson<CreateOrgNode>,
) -> AppResult<(StatusCode, Json<OrgNodeView>)> {
    can(&p, Action::Create, &node_kind(&p))?;
    let name = required_text(&body.name, "name", MAX_NAME)?;
    let title = optional_text(body.title.as_deref(), "title", MAX_TITLE)?;
    let mut tx = state.pool.begin().await?;
    lock_tree(&mut tx, &p.org_id).await?;
    if let Some(pid) = &body.parent_id {
        load_node(&mut tx, &p.org_id, pid).await?;
    }
    if let Some(uid) = &body.user_id {
        check_user(&mut tx, &p.org_id, uid, None).await?;
    }
    let id: String = sqlx::query_scalar(
        "INSERT INTO org_nodes (org_id, name, title, parent_id, user_id, position)
         VALUES ($1, $2, $3, $4, $5,
                 (SELECT COALESCE(MAX(position) + 1, 0) FROM org_nodes
                  WHERE org_id = $1 AND parent_id IS NOT DISTINCT FROM $4))
         RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&name)
    .bind(&title)
    .bind(&body.parent_id)
    .bind(&body.user_id)
    .fetch_one(&mut *tx)
    .await
    .map_err(map_db)?;
    let node = load_node(&mut tx, &p.org_id, &id).await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(node_json(&node)),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(node)))
}

/// Edita nombre, cargo y usuario vinculado (ADMIN).
#[utoipa::path(put, path = "/org-nodes/{id}", tag = "organigrama", params(("id" = String, Path)), request_body = UpdateOrgNode,
    responses((status = 200, body = OrgNodeView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)))]
async fn update_node(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<UpdateOrgNode>,
) -> AppResult<Json<OrgNodeView>> {
    can(&p, Action::Update, &node_kind(&p))?;
    let name = required_text(&body.name, "name", MAX_NAME)?;
    let title = optional_text(body.title.as_deref(), "title", MAX_TITLE)?;
    let mut tx = state.pool.begin().await?;
    lock_tree(&mut tx, &p.org_id).await?;
    let before = load_node(&mut tx, &p.org_id, &id).await?;
    if let Some(uid) = &body.user_id {
        check_user(&mut tx, &p.org_id, uid, Some(&id)).await?;
    }
    sqlx::query(
        "UPDATE org_nodes SET name = $3, title = $4, user_id = $5 WHERE id = $1 AND org_id = $2",
    )
    .bind(&id)
    .bind(&p.org_id)
    .bind(&name)
    .bind(&title)
    .bind(&body.user_id)
    .execute(&mut *tx)
    .await
    .map_err(map_db)?;
    let after = load_node(&mut tx, &p.org_id, &id).await?;
    let (b, a) = before_after(&node_json(&before), &node_json(&after));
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

/// Mueve un nodo a otro padre y/o posición (ADMIN). Rechaza ciclos (400).
#[utoipa::path(post, path = "/org-nodes/{id}/move", tag = "organigrama", params(("id" = String, Path)), request_body = MoveOrgNode,
    responses((status = 200, body = OrgNodeView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn move_node(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<MoveOrgNode>,
) -> AppResult<Json<OrgNodeView>> {
    can(&p, Action::Move, &node_kind(&p))?;
    let mut tx = state.pool.begin().await?;
    lock_tree(&mut tx, &p.org_id).await?;
    let before = load_node(&mut tx, &p.org_id, &id).await?;
    if let Some(pid) = &body.parent_id {
        load_node(&mut tx, &p.org_id, pid).await?;
        if in_subtree(&mut tx, &p.org_id, &id, pid).await? {
            return Err(cycle_error());
        }
    }
    let same_parent = before.parent_id == body.parent_id;
    let old_siblings = children(&mut tx, &p.org_id, before.parent_id.as_deref()).await?;
    let mut new_siblings = if same_parent {
        old_siblings.clone()
    } else {
        children(&mut tx, &p.org_id, body.parent_id.as_deref()).await?
    };
    new_siblings.retain(|s| s != &id);
    let idx = body
        .position
        .map(|x| x.clamp(0, new_siblings.len() as i32) as usize)
        .unwrap_or(new_siblings.len());
    new_siblings.insert(idx, id.clone());
    if same_parent && before.position == idx as i32 {
        tx.rollback().await?;
        return Ok(Json(before));
    }
    if !same_parent {
        sqlx::query("UPDATE org_nodes SET parent_id = $3 WHERE id = $1 AND org_id = $2")
            .bind(&id)
            .bind(&p.org_id)
            .bind(&body.parent_id)
            .execute(&mut *tx)
            .await
            .map_err(map_db)?;
        let remaining: Vec<String> = old_siblings.into_iter().filter(|s| s != &id).collect();
        write_positions(&mut tx, &p.org_id, &remaining).await?;
    }
    write_positions(&mut tx, &p.org_id, &new_siblings).await?;
    let after = load_node(&mut tx, &p.org_id, &id).await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "moved",
            before: Some(json!({ "parentId": before.parent_id, "position": before.position })),
            after: Some(json!({ "parentId": after.parent_id, "position": after.position })),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(after))
}

/// Borra un nodo (ADMIN). Sus hijos pasan a su padre (al final), y cada movimiento queda trazado.
#[utoipa::path(delete, path = "/org-nodes/{id}", tag = "organigrama", params(("id" = String, Path)),
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
async fn delete_node(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    can(&p, Action::Delete, &node_kind(&p))?;
    let mut tx = state.pool.begin().await?;
    lock_tree(&mut tx, &p.org_id).await?;
    let node = load_node(&mut tx, &p.org_id, &id).await?;
    let kids = children(&mut tx, &p.org_id, Some(&id)).await?;
    let mut siblings: Vec<String> = children(&mut tx, &p.org_id, node.parent_id.as_deref())
        .await?
        .into_iter()
        .filter(|s| s != &id)
        .collect();
    let base = siblings.len();
    if !kids.is_empty() {
        sqlx::query("UPDATE org_nodes SET parent_id = $3 WHERE org_id = $1 AND parent_id = $2")
            .bind(&p.org_id)
            .bind(&id)
            .bind(&node.parent_id)
            .execute(&mut *tx)
            .await
            .map_err(map_db)?;
    }
    for (i, kid) in kids.iter().enumerate() {
        let old_pos: i32 =
            sqlx::query_scalar("SELECT position FROM org_nodes WHERE id = $1 AND org_id = $2")
                .bind(kid)
                .bind(&p.org_id)
                .fetch_one(&mut *tx)
                .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: ENTITY,
                entity_id: kid,
                action: "moved",
                before: Some(json!({ "parentId": id, "position": old_pos })),
                after: Some(json!({ "parentId": node.parent_id, "position": base + i })),
                reason: Some("su nodo padre fue eliminado"),
            },
        )
        .await?;
    }
    siblings.extend(kids.iter().cloned());
    sqlx::query("DELETE FROM org_nodes WHERE id = $1 AND org_id = $2")
        .bind(&id)
        .bind(&p.org_id)
        .execute(&mut *tx)
        .await?;
    write_positions(&mut tx, &p.org_id, &siblings).await?;
    let mut before = node_json(&node);
    before["childIds"] = json!(kids);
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
