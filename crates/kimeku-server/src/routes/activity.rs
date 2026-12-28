//! Auditoría: `GET /api/activity` (solo ADMIN), registro de toda la organización con
//! filtros y paginación por cursor. Las líneas de tiempo por entidad (p. ej.
//! `GET /api/processes/{id}/activity`) reutilizan [`ActivityItem`] y [`fetch`].

use axum::Json;
use axum::extract::{Query, State};
use kimeku_authz::{Action, Kind, Resource, can};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Postgres, QueryBuilder};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::auth::Auth;
use crate::domain::processes::{MAX_ID_LEN, clamp_limit, rfc3339};
use crate::{AppError, AppResult, AppState};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(list_activity))
}

/// Una entrada de `activity_log`.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ActivityItem {
    /// Id incremental (sirve de cursor).
    pub id: i64,
    pub entity_type: String,
    pub entity_id: String,
    /// `created` | `updated` | `moved` | `reordered` | `deleted` | `restored` | ...
    pub action: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    /// `user` | `api_key` | `system`
    pub actor_kind: String,
    pub api_key_id: Option<String>,
    #[schema(value_type = Option<Object>)]
    pub before: Option<serde_json::Value>,
    #[schema(value_type = Option<Object>)]
    pub after: Option<serde_json::Value>,
    pub reason: Option<String>,
    /// RFC 3339 (UTC).
    pub created_at: String,
}

/// Página de entradas (más recientes primero).
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ActivityPage {
    pub items: Vec<ActivityItem>,
    /// Pasar como `cursor` para la página siguiente; `null` si no hay más.
    pub next_cursor: Option<i64>,
}

/// Filtros de una consulta de actividad (todos opcionales, salvo la organización).
#[derive(Debug, Default)]
pub struct Filter<'a> {
    pub org_id: &'a str,
    pub entity_type: Option<&'a str>,
    pub entity_ids: Option<&'a [String]>,
    pub actor_id: Option<&'a str>,
    /// RFC 3339 ya validado.
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<i64>,
    pub limit: i64,
}

/// Consulta paginada de `activity_log` (siempre filtrada por organización).
pub async fn fetch(conn: &mut PgConnection, f: Filter<'_>) -> Result<ActivityPage, AppError> {
    let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(concat!(
        "SELECT a.id, a.entity_type, a.entity_id, a.action, a.actor_id, u.name AS actor_name,
                a.actor_kind, a.api_key_id, a.before, a.after, a.reason, ",
        rfc3339!("a.created_at"),
        " AS created_at
         FROM activity_log a LEFT JOIN users u ON u.id = a.actor_id AND u.org_id = a.org_id
         WHERE a.org_id = "
    ));
    qb.push_bind(f.org_id.to_owned());
    if let Some(t) = f.entity_type {
        qb.push(" AND a.entity_type = ").push_bind(t.to_owned());
    }
    if let Some(ids) = f.entity_ids {
        qb.push(" AND a.entity_id = ANY(")
            .push_bind(ids.to_vec())
            .push(")");
    }
    if let Some(a) = f.actor_id {
        qb.push(" AND a.actor_id = ").push_bind(a.to_owned());
    }
    if let Some(from) = f.from {
        qb.push(" AND a.created_at >= ")
            .push_bind(from)
            .push("::timestamptz");
    }
    if let Some(to) = f.to {
        qb.push(" AND a.created_at < ")
            .push_bind(to)
            .push("::timestamptz");
    }
    if let Some(c) = f.cursor {
        qb.push(" AND a.id < ").push_bind(c);
    }
    qb.push(" ORDER BY a.id DESC LIMIT ").push_bind(f.limit + 1);
    let mut items: Vec<ActivityItem> = qb.build_query_as().fetch_all(&mut *conn).await?;
    let next_cursor = if items.len() as i64 > f.limit {
        items.truncate(f.limit as usize);
        items.last().map(|i| i.id)
    } else {
        None
    };
    Ok(ActivityPage { items, next_cursor })
}

/// Valida una fecha RFC 3339 de un filtro.
pub fn parse_ts(value: Option<&str>, field: &str) -> Result<Option<String>, AppError> {
    match value {
        None | Some("") => Ok(None),
        Some(v) => v
            .parse::<jiff::Timestamp>()
            .map(|t| Some(t.to_string()))
            .map_err(|_| AppError::bad_request(format!("{field}: fecha RFC 3339 no válida"))),
    }
}

fn short(value: Option<&str>, field: &str, max: usize) -> Result<Option<String>, AppError> {
    match value {
        None | Some("") => Ok(None),
        Some(v) if v.len() > max => Err(AppError::bad_request(format!("{field}: demasiado largo"))),
        Some(v) => Ok(Some(v.to_owned())),
    }
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ActivityQuery {
    /// `process`, `area`, `client`, `tag`, `org_node`, ...
    pub entity_type: Option<String>,
    pub entity_id: Option<String>,
    pub actor_id: Option<String>,
    /// Desde (incluida), RFC 3339.
    pub from: Option<String>,
    /// Hasta (excluida), RFC 3339.
    pub to: Option<String>,
    /// Por defecto 50, máximo 200.
    pub limit: Option<i64>,
    /// `nextCursor` de la página anterior.
    pub cursor: Option<i64>,
}

/// Registro de auditoría de la organización (solo ADMIN).
#[utoipa::path(
    get,
    path = "/activity",
    tag = "actividad",
    params(ActivityQuery),
    responses(
        (status = 200, body = ActivityPage),
        (status = 400, body = crate::error::ErrorBody),
        (status = 401, body = crate::error::ErrorBody),
        (status = 403, body = crate::error::ErrorBody)
    )
)]
async fn list_activity(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ActivityQuery>,
) -> AppResult<Json<ActivityPage>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::ActivityLog,
        },
    )?;
    let entity_type = short(q.entity_type.as_deref(), "entityType", 50)?;
    let entity_id = short(q.entity_id.as_deref(), "entityId", MAX_ID_LEN)?;
    let actor_id = short(q.actor_id.as_deref(), "actorId", MAX_ID_LEN)?;
    let ids = entity_id.map(|e| vec![e]);
    let mut conn = state.pool.acquire().await?;
    let page = fetch(
        &mut conn,
        Filter {
            org_id: &p.org_id,
            entity_type: entity_type.as_deref(),
            entity_ids: ids.as_deref(),
            actor_id: actor_id.as_deref(),
            from: parse_ts(q.from.as_deref(), "from")?,
            to: parse_ts(q.to.as_deref(), "to")?,
            cursor: q.cursor,
            limit: clamp_limit(q.limit),
        },
    )
    .await?;
    Ok(Json(page))
}
