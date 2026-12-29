//! Auditoría: `GET /api/activity` (solo ADMIN), registro de toda la organización con
//! filtros y paginación por cursor. `GET /api/activity/feed`: lo que ha pasado en lo que
//! quien consulta puede ver (panel de inicio, cualquier usuario interno). Las líneas de tiempo por entidad (p. ej.
//! `GET /api/processes/{id}/activity`) reutilizan [`ActivityItem`] y [`fetch`].

use axum::Json;
use axum::extract::{Query, State};
use kimeku_authz::{Action, Kind, Principal, ProcessInfo, Resource, Scope, can};
use serde::{Deserialize, Serialize};
use sqlx::{PgConnection, Postgres, QueryBuilder};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::auth::Auth;
use crate::domain::processes::{MAX_ID_LEN, clamp_limit, rfc3339};
use crate::domain::search::process_visible_internal_sql;
use crate::{AppError, AppResult, AppState};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_activity))
        .routes(routes!(activity_feed))
}

/// Quién hizo un cambio.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ActorKind {
    User,
    ApiKey,
    System,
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
    #[schema(value_type = ActorKind)]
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

// ───────────────────────── Feed (no ADMIN) ─────────────────────────

/// Entrada del feed: qué pasó, sobre qué y quién (sin antes/después).
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FeedItem {
    pub id: i64,
    /// `process` | `bitacora` | `todo` | `historial`
    pub entity_type: String,
    pub entity_id: String,
    /// Título actual de la entidad.
    pub entity_title: Option<String>,
    pub action: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    #[schema(value_type = ActorKind)]
    pub actor_kind: String,
    pub reason: Option<String>,
    /// RFC 3339 (UTC).
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FeedPage {
    pub items: Vec<FeedItem>,
    /// Pasar como `cursor` para la página siguiente; `null` si no hay más.
    pub next_cursor: Option<i64>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct FeedQuery {
    /// Por defecto 50, máximo 200.
    pub limit: Option<i64>,
    /// `nextCursor` de la página anterior.
    pub cursor: Option<i64>,
}

#[derive(sqlx::FromRow)]
struct FeedRow {
    id: i64,
    entity_type: String,
    entity_id: String,
    entity_title: Option<String>,
    action: String,
    actor_id: Option<String>,
    actor_name: Option<String>,
    actor_kind: String,
    reason: Option<String>,
    created_at: String,
    process_created_by: Option<String>,
    before: Option<serde_json::Value>,
    after: Option<serde_json::Value>,
}

/// SQL del feed. Parámetros: `$1` org, `$2` usuario, `$3` es ADMIN, `$4` áreas del usuario,
/// `$5` cursor, `$6` límite, `$7..$10` scopes de lectura (procesos, bitácora, todos, historial).
fn feed_sql() -> String {
    let vis_pr = process_visible_internal_sql("pr", 2, 3, 4);
    let vis_bp = process_visible_internal_sql("bpp", 2, 3, 4);
    let vis_hp = process_visible_internal_sql("hp", 2, 3, 4);
    format!(
        "WITH RECURSIVE tree(id) AS (
             SELECT id FROM org_nodes WHERE org_id = $1 AND user_id = $2
             UNION
             SELECT n.id FROM org_nodes n JOIN tree t ON n.parent_id = t.id WHERE n.org_id = $1
         ), subs AS (
             SELECT DISTINCT n.user_id FROM org_nodes n JOIN tree t ON n.id = t.id
             WHERE n.org_id = $1 AND n.user_id IS NOT NULL AND n.user_id <> $2
         )
         SELECT a.id, a.entity_type, a.entity_id,
                COALESCE(pr.title, b.title, td.title, h.title) AS entity_title,
                a.action, a.actor_id, u.name AS actor_name, a.actor_kind, a.reason,
                {created_at} AS created_at,
                pr.created_by AS process_created_by, a.before, a.after
         FROM activity_log a
         LEFT JOIN users u ON u.id = a.actor_id AND u.org_id = a.org_id
         LEFT JOIN processes pr ON a.entity_type = 'process' AND pr.id = a.entity_id AND pr.org_id = a.org_id
         LEFT JOIN bitacoras b ON a.entity_type = 'bitacora' AND b.id = a.entity_id AND b.org_id = a.org_id
         LEFT JOIN todos td ON a.entity_type = 'todo' AND td.id = a.entity_id AND td.org_id = a.org_id
         LEFT JOIN historiales h ON a.entity_type = 'historial' AND h.id = a.entity_id AND h.org_id = a.org_id
         LEFT JOIN processes hp ON hp.id = h.process_id AND hp.org_id = a.org_id
         WHERE a.org_id = $1
           AND a.entity_type IN ('process', 'bitacora', 'todo', 'historial')
           AND ($5::bigint IS NULL OR a.id < $5)
           AND (
                ($7 AND pr.id IS NOT NULL AND {vis_pr})
             OR ($8 AND b.id IS NOT NULL AND (b.author_id IS NOT DISTINCT FROM $2 OR NOT EXISTS (
                    SELECT 1 FROM bitacora_processes bp JOIN processes bpp ON bpp.id = bp.process_id
                    WHERE bp.bitacora_id = b.id AND NOT {vis_bp})))
             OR ($9 AND td.id IS NOT NULL AND (td.owner_id = $2 OR $3 OR td.owner_id IN (SELECT user_id FROM subs)))
             OR ($10 AND h.id IS NOT NULL AND (h.owner_id IS NOT DISTINCT FROM $2
                    OR (($3 OR h.owner_id IN (SELECT user_id FROM subs)) AND {vis_hp})))
           )
         ORDER BY a.id DESC
         LIMIT $6",
        created_at = rfc3339!("a.created_at"),
    )
}

/// Áreas registradas en un `before`/`after` (si las hay).
fn logged_area_ids(v: Option<&serde_json::Value>) -> Option<Vec<String>> {
    let arr = v?.get("areaIds")?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect(),
    )
}

/// Oculta el motivo de una entrada de proceso si, con las áreas que tenía entonces, `p` no
/// habría podido verlo (mismo criterio que la línea de tiempo del proceso).
fn feed_item(p: &Principal, r: FeedRow) -> FeedItem {
    let mut reason = r.reason;
    if r.entity_type == "process" {
        let hidden = [r.before.as_ref(), r.after.as_ref()]
            .into_iter()
            .filter_map(logged_area_ids)
            .any(|area_ids| {
                can(
                    p,
                    Action::Read,
                    &Resource::Process(ProcessInfo {
                        org_id: p.org_id.clone(),
                        created_by: r.process_created_by.clone(),
                        area_ids,
                        client_ids: Vec::new(),
                    }),
                )
                .is_err()
            });
        if hidden {
            reason = None;
        }
    }
    FeedItem {
        id: r.id,
        entity_type: r.entity_type,
        entity_id: r.entity_id,
        entity_title: r.entity_title,
        action: r.action,
        actor_id: r.actor_id,
        actor_name: r.actor_name,
        actor_kind: r.actor_kind,
        reason,
        created_at: r.created_at,
    }
}

/// Actividad reciente de lo que quien consulta puede ver: procesos visibles (regla de
/// áreas), bitácoras que puede leer, y actividades e historiales propios y de sus
/// subordinados en el organigrama. Nunca de otra organización. `CLIENT`: 403.
/// La autorización se resuelve en la consulta SQL. Sin antes/después (usar la línea de
/// tiempo de cada entidad).
#[utoipa::path(
    get,
    path = "/activity/feed",
    tag = "actividad",
    params(FeedQuery),
    responses(
        (status = 200, body = FeedPage),
        (status = 401, body = crate::error::ErrorBody),
        (status = 403, body = crate::error::ErrorBody)
    )
)]
async fn activity_feed(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<FeedQuery>,
) -> AppResult<Json<FeedPage>> {
    if !p.role.is_internal() {
        return Err(AppError::Forbidden);
    }
    let scopes = [
        Scope::ReadProcesses,
        Scope::ReadBitacora,
        Scope::ReadTodos,
        Scope::ReadHistorial,
    ]
    .map(|s| p.has_scope(s));
    if !scopes.iter().any(|s| *s) {
        return Err(AppError::Forbidden);
    }
    let limit = clamp_limit(q.limit);
    let mut rows: Vec<FeedRow> = sqlx::query_as(sqlx::AssertSqlSafe(feed_sql()))
        .bind(&p.org_id)
        .bind(&p.user_id)
        .bind(p.is_admin())
        .bind(&p.area_ids)
        .bind(q.cursor)
        .bind(limit + 1)
        .bind(scopes[0])
        .bind(scopes[1])
        .bind(scopes[2])
        .bind(scopes[3])
        .fetch_all(&state.pool)
        .await?;
    let next_cursor = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last().map(|r| r.id)
    } else {
        None
    };
    let items = rows.into_iter().map(|r| feed_item(&p, r)).collect();
    Ok(Json(FeedPage { items, next_cursor }))
}
