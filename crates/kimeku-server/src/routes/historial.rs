//! Historial: ejecución manual de un proceso, paso a paso, con trazabilidad completa.
//!
//! - Los pasos son los hijos directos del proceso, en orden (si no tiene hijos, un único
//!   paso: el propio proceso). Se guarda la versión del proceso ejecutada.
//! - Solo usuarios internos que ven el proceso. `CLIENT` nunca.
//! - Avanzar pasos e iniciar/terminar/cancelar: el dueño (EDITOR+), su superior en el
//!   organigrama (EDITOR+, [`Resource::HistorialRun`]) o un ADMIN.
//! - Comentar y adjuntar: EDITOR+ que vea el historial.
//! - Cada transición queda en `activity_log` (entidad `historial`) en la misma transacción:
//!   es la "trazabilidad de ejecución".

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use kimeku_authz::{Action, Kind, Principal, Resource, can};
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::attachments::{self, AttachmentView, Parent};
use crate::auth::Auth;
use crate::domain::files::{self as fdom, ownership};
use crate::domain::flows::store::finish_tx;
use crate::domain::historial::timeline::{self, TimelinePage, TimelineQuery};
use crate::domain::historial::ts;
use crate::domain::todos::hierarchy;
use crate::routes::bitacora::{
    page_limit, require_read, validate_ids, validate_text, validate_title,
};
use crate::{AppError, AppResult, AppState};

pub const MAX_NOTES: usize = 10_000;
pub const MAX_COMMENT: usize = 5_000;
const MAX_ID: usize = 64;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_historiales, create_historial))
        .routes(routes!(get_historial, delete_historial))
        .routes(routes!(start_historial))
        .routes(routes!(finish_historial))
        .routes(routes!(cancel_historial))
        .routes(routes!(start_step))
        .routes(routes!(finish_step))
        .routes(routes!(skip_step))
        .routes(routes!(add_comment))
        .routes(routes!(attach_files))
        .routes(routes!(historial_activity))
}

// ───────────────────────── Tipos ─────────────────────────

/// Estado de un historial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HistorialStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}

/// Estado de un paso de un historial.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum HistorialStepStatus {
    Pending,
    InProgress,
    Completed,
    Skipped,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct HistorialSummary {
    pub id: String,
    pub title: String,
    pub process_id: String,
    pub process_title: String,
    pub process_version: Option<i32>,
    pub owner_id: Option<String>,
    pub owner_name: Option<String>,
    #[schema(value_type = HistorialStatus)]
    pub status: String,
    pub steps_total: i64,
    pub steps_done: i64,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HistorialPage {
    pub items: Vec<HistorialSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct StepComment {
    pub id: String,
    pub author_id: Option<String>,
    pub author_name: Option<String>,
    pub content: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HistorialStep {
    pub id: String,
    pub process_id: String,
    pub process_title: String,
    pub position: i32,
    #[schema(value_type = HistorialStepStatus)]
    pub status: String,
    pub notes: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub comments: Vec<StepComment>,
    pub attachments: Vec<AttachmentView>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct HistorialDetail {
    #[serde(flatten)]
    pub summary: HistorialSummary,
    pub notes: Option<String>,
    pub steps: Vec<HistorialStep>,
    /// Si quien consulta puede iniciar/terminar/cancelar y avanzar pasos (dueño, su
    /// superior en el organigrama o ADMIN; siempre EDITOR+).
    pub can_execute: bool,
    /// Si puede comentar y adjuntar en los pasos.
    pub can_comment: bool,
    /// Si puede borrarlo (ADMIN).
    pub can_delete: bool,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ListQuery {
    pub limit: Option<i64>,
    pub cursor: Option<String>,
    pub process_id: Option<String>,
    #[param(value_type = Option<HistorialStatus>)]
    pub status: Option<String>,
    pub owner_id: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateHistorial {
    pub process_id: String,
    pub title: String,
    pub notes: Option<String>,
}

/// Cuerpo opcional de las transiciones de un paso.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StepTransition {
    /// Nota del paso (motivo al omitir, resultado al terminar).
    pub notes: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NewComment {
    pub content: String,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AttachFiles {
    pub file_ids: Vec<String>,
}

// ───────────────────────── Carga y autorización ─────────────────────────

fn check_id(id: &str) -> AppResult<()> {
    if id.is_empty() || id.len() > MAX_ID {
        Err(AppError::NotFound)
    } else {
        Ok(())
    }
}

/// Recurso de un historial; 404 si no existe o no es visible.
async fn load_resource(conn: &mut PgConnection, p: &Principal, id: &str) -> AppResult<Resource> {
    check_id(id)?;
    let res = ownership::historial_resource(conn, &p.org_id, id)
        .await?
        .ok_or(AppError::NotFound)?;
    require_read(p, &res)?;
    Ok(res)
}

/// Recurso con los datos del organigrama ([`Resource::HistorialRun`]): además del dueño,
/// su superior puede ejecutar. Para otros recursos lo devuelve tal cual.
async fn run_resource(
    conn: &mut PgConnection,
    p: &Principal,
    res: Resource,
) -> AppResult<Resource> {
    let Resource::Historial { process, owner_id } = res else {
        return Ok(res);
    };
    let owner_is_subordinate = match owner_id.as_deref() {
        Some(owner) if owner != p.user_id && p.role.is_internal() => {
            hierarchy::is_ancestor(conn, &p.org_id, &p.user_id, owner).await?
        }
        _ => false,
    };
    Ok(Resource::HistorialRun {
        process,
        owner_id,
        owner_is_subordinate,
    })
}

/// Como [`load_resource`], con los datos del organigrama (para ejecutar).
async fn load_run_resource(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
) -> AppResult<Resource> {
    let res = load_resource(conn, p, id).await?;
    run_resource(conn, p, res).await
}

/// Autoriza `Execute` **sin bloquear** (se repite con el bloqueo tomado).
async fn preauthorize_execute(state: &AppState, p: &Principal, id: &str) -> AppResult<()> {
    let mut conn = state.pool.acquire().await?;
    let res = load_run_resource(&mut conn, p, id).await?;
    can(p, Action::Execute, &res)?;
    Ok(())
}

/// Bloquea el historial (`FOR UPDATE`) y devuelve su estado; 404 si no existe.
async fn lock_historial(conn: &mut PgConnection, org_id: &str, id: &str) -> AppResult<String> {
    check_id(id)?;
    sqlx::query_scalar("SELECT status FROM historiales WHERE id = $1 AND org_id = $2 FOR UPDATE")
        .bind(id)
        .bind(org_id)
        .fetch_optional(conn)
        .await?
        .ok_or(AppError::NotFound)
}

/// Historial de un paso (de la organización); 404 si no existe.
async fn step_historial(conn: &mut PgConnection, org_id: &str, step_id: &str) -> AppResult<String> {
    check_id(step_id)?;
    sqlx::query_scalar(
        "SELECT h.id FROM historial_steps s JOIN historiales h ON h.id = s.historial_id
         WHERE s.id = $1 AND h.org_id = $2",
    )
    .bind(step_id)
    .bind(org_id)
    .fetch_optional(conn)
    .await?
    .ok_or(AppError::NotFound)
}

const SUMMARY_SELECT: &str = concat!(
    "SELECT h.id, h.title, h.process_id, pr.title AS process_title, h.process_version,
            h.owner_id, u.name AS owner_name, h.status,
            (SELECT count(*) FROM historial_steps s WHERE s.historial_id = h.id) AS steps_total,
            (SELECT count(*) FROM historial_steps s WHERE s.historial_id = h.id
               AND s.status IN ('COMPLETED','SKIPPED')) AS steps_done, ",
    ts!("h.started_at"),
    " AS started_at, ",
    ts!("h.finished_at"),
    " AS finished_at, ",
    ts!("h.created_at"),
    " AS created_at
     FROM historiales h
     JOIN processes pr ON pr.id = h.process_id
     LEFT JOIN users u ON u.id = h.owner_id "
);

/// Título que se muestra en los pasos cuyo proceso no puede leer quien consulta.
pub const HIDDEN_STEP_TITLE: &str = "(sin acceso)";

/// Detalle del historial tal como lo ve `p`: los pasos cuyo proceso no puede leer se
/// muestran con el título [`HIDDEN_STEP_TITLE`] y sin adjuntos.
async fn load_detail(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
) -> AppResult<HistorialDetail> {
    let org_id = p.org_id.as_str();
    let summary: HistorialSummary = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SUMMARY_SELECT} WHERE h.id = $1 AND h.org_id = $2"
    )))
    .bind(id)
    .bind(org_id)
    .fetch_one(&mut *conn)
    .await?;
    let notes: Option<String> = sqlx::query_scalar("SELECT notes FROM historiales WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *conn)
        .await?;
    #[allow(clippy::type_complexity)]
    let steps: Vec<(
        String,
        String,
        String,
        i32,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
    )> = sqlx::query_as(concat!(
        "SELECT s.id, s.process_id, pr.title, s.position, s.status, s.notes, ",
        ts!("s.started_at"),
        ", ",
        ts!("s.finished_at"),
        " FROM historial_steps s JOIN processes pr ON pr.id = s.process_id
         WHERE s.historial_id = $1 ORDER BY s.position, s.id"
    ))
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let step_ids: Vec<String> = steps.iter().map(|s| s.0.clone()).collect();
    let step_processes: Vec<String> = steps.iter().map(|s| s.1.clone()).collect();
    let infos = ownership::process_infos(conn, org_id, &step_processes).await?;
    let readable = |pid: &str| {
        infos
            .get(pid)
            .is_some_and(|i| can(p, Action::Read, &Resource::Process(i.clone())).is_ok())
    };
    let comments: Vec<(String, StepComment)> = {
        #[allow(clippy::type_complexity)]
        let rows: Vec<(
            String,
            String,
            Option<String>,
            Option<String>,
            String,
            String,
        )> = sqlx::query_as(concat!(
            "SELECT c.step_id, c.id, c.author_id, u.name, c.content, ",
            ts!("c.created_at"),
            " FROM historial_step_comments c LEFT JOIN users u ON u.id = c.author_id
                 WHERE c.step_id = ANY($1) ORDER BY c.created_at, c.id"
        ))
        .bind(&step_ids)
        .fetch_all(&mut *conn)
        .await?;
        rows.into_iter()
            .map(
                |(step_id, id, author_id, author_name, content, created_at)| {
                    (
                        step_id,
                        StepComment {
                            id,
                            author_id,
                            author_name,
                            content,
                            created_at,
                        },
                    )
                },
            )
            .collect()
    };
    let mut comments = comments;
    let mut out_steps = Vec::with_capacity(steps.len());
    for (sid, process_id, process_title, position, status, notes, started_at, finished_at) in steps
    {
        let (mine, rest): (Vec<_>, Vec<_>) = comments.into_iter().partition(|(s, _)| *s == sid);
        comments = rest;
        let visible = readable(&process_id);
        let (process_title, atts) = if visible {
            (
                process_title,
                attachments::list(conn, Parent::HistorialStep(&sid)).await?,
            )
        } else {
            (HIDDEN_STEP_TITLE.to_string(), Vec::new())
        };
        out_steps.push(HistorialStep {
            id: sid,
            process_id,
            process_title,
            position,
            status,
            notes,
            started_at,
            finished_at,
            comments: mine.into_iter().map(|(_, c)| c).collect(),
            attachments: atts,
        });
    }
    let res = ownership::historial_resource(conn, org_id, id)
        .await?
        .ok_or(AppError::NotFound)?;
    let can_comment = can(p, Action::Comment, &res).is_ok();
    let can_delete = can(p, Action::Delete, &res).is_ok();
    let run = run_resource(conn, p, res).await?;
    Ok(HistorialDetail {
        summary,
        notes,
        steps: out_steps,
        can_execute: can(p, Action::Execute, &run).is_ok(),
        can_comment,
        can_delete,
    })
}

async fn record(
    conn: &mut PgConnection,
    p: &Principal,
    historial_id: &str,
    action: &str,
    before: Option<serde_json::Value>,
    after: Option<serde_json::Value>,
    reason: Option<&str>,
) -> AppResult<()> {
    activity::record(
        conn,
        p,
        Entry {
            entity_type: "historial",
            entity_id: historial_id,
            action,
            before,
            after,
            reason,
        },
    )
    .await?;
    Ok(())
}

// ───────────────────────── Historial ─────────────────────────

/// Lista los historiales visibles (filtros: proceso, estado, dueño).
#[utoipa::path(
    get,
    path = "/historial",
    tag = "historial",
    params(ListQuery),
    responses((status = 200, body = HistorialPage), (status = 400), (status = 401), (status = 403)),
    security(("session" = []), ("api_key" = []))
)]
async fn list_historiales(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<HistorialPage>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Historial,
        },
    )?;
    if !p.role.is_internal() {
        return Err(AppError::Forbidden);
    }
    if let Some(s) = &q.status
        && !matches!(
            s.as_str(),
            "PENDING" | "IN_PROGRESS" | "COMPLETED" | "CANCELLED"
        )
    {
        return Err(AppError::bad_request("estado no válido"));
    }
    let limit = page_limit(q.limit);
    let mut conn = state.pool.acquire().await?;
    let rows: Vec<HistorialSummary> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{SUMMARY_SELECT}
         WHERE h.org_id = $1
           AND ($2::text IS NULL OR h.process_id = $2)
           AND ($3::text IS NULL OR h.status = $3)
           AND ($4::text IS NULL OR h.owner_id = $4)
           AND ($5::text IS NULL OR (h.created_at, h.id) <
                (SELECT c.created_at, c.id FROM historiales c WHERE c.id = $5 AND c.org_id = $1))
           AND ($6 OR pr.created_by IS NOT DISTINCT FROM $7
                OR NOT EXISTS (SELECT 1 FROM process_areas pa WHERE pa.process_id = pr.id)
                OR EXISTS (SELECT 1 FROM process_areas pa
                           WHERE pa.process_id = pr.id AND pa.area_id = ANY($8)))
         ORDER BY h.created_at DESC, h.id DESC
         LIMIT $9"
    )))
    .bind(&p.org_id)
    .bind(q.process_id.as_deref())
    .bind(q.status.as_deref())
    .bind(q.owner_id.as_deref())
    .bind(q.cursor.as_deref())
    .bind(p.is_admin())
    .bind(&p.user_id)
    .bind(&p.area_ids)
    .bind(limit + 1)
    .fetch_all(&mut *conn)
    .await?;
    let has_more = rows.len() as i64 > limit;
    let rows: Vec<_> = rows.into_iter().take(limit as usize).collect();
    let next_cursor = if has_more {
        rows.last().map(|r| r.id.clone())
    } else {
        None
    };
    // Defensa en profundidad: la decisión final es de `can()`.
    let pids: Vec<String> = rows.iter().map(|r| r.process_id.clone()).collect();
    let infos = ownership::process_infos(&mut conn, &p.org_id, &pids).await?;
    let items = rows
        .into_iter()
        .filter(|r| {
            infos.get(&r.process_id).is_some_and(|info| {
                can(
                    &p,
                    Action::Read,
                    &Resource::Historial {
                        process: info.clone(),
                        owner_id: r.owner_id.clone(),
                    },
                )
                .is_ok()
            })
        })
        .collect();
    Ok(Json(HistorialPage { items, next_cursor }))
}

/// Inicia el registro de ejecución de un proceso (estado `PENDING`).
#[utoipa::path(
    post,
    path = "/historial",
    tag = "historial",
    request_body = CreateHistorial,
    responses((status = 201, body = HistorialDetail), (status = 400), (status = 401), (status = 403)),
    security(("session" = []), ("api_key" = []))
)]
async fn create_historial(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(body): Json<CreateHistorial>,
) -> AppResult<(StatusCode, Json<HistorialDetail>)> {
    can(
        &p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Historial,
        },
    )?;
    let title = validate_title(&body.title)?;
    let notes = validate_text(body.notes.as_deref(), MAX_NOTES, "las notas")?;
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let id = create_in_tx(
            &mut tx,
            &p,
            &body.process_id,
            &title,
            notes.as_deref(),
            None,
        )
        .await?;
        load_detail(&mut tx, &p, &id).await
    }
    .await;
    let detail = finish_tx(tx, r).await?;
    Ok((StatusCode::CREATED, Json(detail)))
}

/// Crea un historial (estado `PENDING`) del proceso `process_id` dentro de la transacción,
/// con sus pasos y la entrada `created` en `activity_log`. El proceso debe ser visible para
/// `p` (400 si no) y `p` debe poder crear historiales (403). `todo_id`: actividad desde la
/// que se inicia (queda en la trazabilidad). Devuelve el id.
pub(crate) async fn create_in_tx(
    tx: &mut PgConnection,
    p: &Principal,
    process_id: &str,
    title: &str,
    notes: Option<&str>,
    todo_id: Option<&str>,
) -> AppResult<String> {
    if process_id.is_empty() || process_id.len() > MAX_ID {
        return Err(AppError::bad_request("proceso no encontrado"));
    }
    let info = ownership::process_info(&mut *tx, &p.org_id, process_id)
        .await?
        .filter(|i| can(p, Action::Read, &Resource::Process(i.clone())).is_ok())
        .ok_or_else(|| AppError::bad_request("proceso no encontrado"))?;
    can(
        p,
        Action::Create,
        &Resource::Historial {
            process: info,
            owner_id: Some(p.user_id.clone()),
        },
    )?;
    let process_version: i32 =
        sqlx::query_scalar("SELECT version FROM processes WHERE id = $1 AND org_id = $2")
            .bind(process_id)
            .bind(&p.org_id)
            .fetch_one(&mut *tx)
            .await?;
    // Pasos: hijos directos en orden; solo los visibles para quien crea.
    let children: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM processes WHERE parent_id = $1 AND org_id = $2 ORDER BY position, id",
    )
    .bind(process_id)
    .bind(&p.org_id)
    .fetch_all(&mut *tx)
    .await?;
    let child_infos = ownership::process_infos(&mut *tx, &p.org_id, &children).await?;
    let mut steps: Vec<String> = children
        .into_iter()
        .filter(|c| {
            child_infos
                .get(c)
                .is_some_and(|i| can(p, Action::Read, &Resource::Process(i.clone())).is_ok())
        })
        .collect();
    if steps.is_empty() {
        steps.push(process_id.to_owned());
    }
    let id: String = sqlx::query_scalar(
        "INSERT INTO historiales (org_id, title, process_id, process_version, owner_id, notes)
         VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
    )
    .bind(&p.org_id)
    .bind(title)
    .bind(process_id)
    .bind(process_version)
    .bind(&p.user_id)
    .bind(notes)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO historial_steps (historial_id, process_id, position)
         SELECT $1, s.pid, (s.ord - 1)::int FROM unnest($2::text[]) WITH ORDINALITY AS s(pid, ord)",
    )
    .bind(&id)
    .bind(&steps)
    .execute(&mut *tx)
    .await?;
    let mut after = serde_json::json!({
        "title": title,
        "processId": process_id,
        "processVersion": process_version,
        "stepProcessIds": steps,
        "notes": notes,
    });
    if let Some(t) = todo_id {
        after["todoId"] = serde_json::json!(t);
    }
    record(tx, p, &id, "created", None, Some(after), None).await?;
    Ok(id)
}

/// Detalle con pasos, comentarios y adjuntos.
#[utoipa::path(
    get,
    path = "/historial/{id}",
    tag = "historial",
    params(("id" = String, Path)),
    responses((status = 200, body = HistorialDetail), (status = 401), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn get_historial(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<HistorialDetail>> {
    let mut conn = state.pool.acquire().await?;
    load_resource(&mut conn, &p, &id).await?;
    Ok(Json(load_detail(&mut conn, &p, &id).await?))
}

/// Borra un historial (ADMIN) con sus pasos, comentarios y adjuntos.
#[utoipa::path(
    delete,
    path = "/historial/{id}",
    tag = "historial",
    params(("id" = String, Path)),
    responses((status = 204), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn delete_historial(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let status = lock_historial(&mut tx, &p.org_id, &id).await?;
        let res = load_resource(&mut tx, &p, &id).await?;
        can(&p, Action::Delete, &res)?;
        let (title, process_id): (String, String) =
            sqlx::query_as("SELECT title, process_id FROM historiales WHERE id = $1")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await?;
        let keys: Vec<String> = sqlx::query_scalar(
            "DELETE FROM files WHERE id IN (
               SELECT a.file_id FROM attachments a JOIN historial_steps s ON s.id = a.historial_step_id
               WHERE s.historial_id = $1)
             RETURNING storage_key",
        )
        .bind(&id)
        .fetch_all(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM historiales WHERE id = $1 AND org_id = $2")
            .bind(&id)
            .bind(&p.org_id)
            .execute(&mut *tx)
            .await?;
        record(
            &mut tx,
            &p,
            &id,
            "deleted",
            Some(serde_json::json!({ "title": title, "processId": process_id, "status": status })),
            None,
            None,
        )
        .await?;
        Ok(keys)
    }
    .await;
    let keys = finish_tx(tx, r).await?;
    for k in keys {
        fdom::remove_stored(&state.config.data_dir, &k).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Transición del historial completo.
async fn transition_historial(
    state: &AppState,
    p: &Principal,
    id: &str,
    from: &[&str],
    to: &str,
    action: &str,
) -> AppResult<HistorialDetail> {
    preauthorize_execute(state, p, id).await?;
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let status = lock_historial(&mut tx, &p.org_id, id).await?;
        let res = load_run_resource(&mut tx, p, id).await?;
        can(p, Action::Execute, &res)?;
        if !from.contains(&status.as_str()) {
            return Err(AppError::bad_request(format!(
                "no se puede pasar de {status} a {to}"
            )));
        }
        sqlx::query(
            "UPDATE historiales SET status = $2,
               started_at = CASE WHEN $2 = 'IN_PROGRESS' THEN COALESCE(started_at, now()) ELSE started_at END,
               finished_at = CASE WHEN $2 IN ('COMPLETED','CANCELLED') THEN now() ELSE finished_at END
             WHERE id = $1",
        )
        .bind(id)
        .bind(to)
        .execute(&mut *tx)
        .await?;
        record(
            &mut tx,
            p,
            id,
            action,
            Some(serde_json::json!({ "status": status })),
            Some(serde_json::json!({ "status": to })),
            None,
        )
        .await?;
        let detail = load_detail(&mut tx, p, id).await?;
        Ok(detail)
    }
    .await;
    let detail = finish_tx(tx, r).await?;
    Ok(detail)
}

/// `PENDING` → `IN_PROGRESS`.
#[utoipa::path(
    post,
    path = "/historial/{id}/start",
    tag = "historial",
    params(("id" = String, Path)),
    responses((status = 200, body = HistorialDetail), (status = 400, description = "Transición no válida"), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn start_historial(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<HistorialDetail>> {
    Ok(Json(
        transition_historial(&state, &p, &id, &["PENDING"], "IN_PROGRESS", "started").await?,
    ))
}

/// `IN_PROGRESS` → `COMPLETED` (los pasos sin terminar quedan como están).
#[utoipa::path(
    post,
    path = "/historial/{id}/finish",
    tag = "historial",
    params(("id" = String, Path)),
    responses((status = 200, body = HistorialDetail), (status = 400, description = "Transición no válida"), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn finish_historial(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<HistorialDetail>> {
    Ok(Json(
        transition_historial(&state, &p, &id, &["IN_PROGRESS"], "COMPLETED", "completed").await?,
    ))
}

/// `PENDING` | `IN_PROGRESS` → `CANCELLED`.
#[utoipa::path(
    post,
    path = "/historial/{id}/cancel",
    tag = "historial",
    params(("id" = String, Path)),
    responses((status = 200, body = HistorialDetail), (status = 400, description = "Transición no válida"), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn cancel_historial(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<HistorialDetail>> {
    Ok(Json(
        transition_historial(
            &state,
            &p,
            &id,
            &["PENDING", "IN_PROGRESS"],
            "CANCELLED",
            "cancelled",
        )
        .await?,
    ))
}

// ───────────────────────── Pasos ─────────────────────────

#[derive(Clone, Copy)]
enum StepOp {
    Start,
    Finish,
    Skip,
}

async fn transition_step(
    state: &AppState,
    p: &Principal,
    step_id: &str,
    op: StepOp,
    body: StepTransition,
) -> AppResult<HistorialDetail> {
    let notes = validate_text(body.notes.as_deref(), MAX_NOTES, "las notas")?;
    {
        let mut conn = state.pool.acquire().await?;
        let hid = step_historial(&mut conn, &p.org_id, step_id).await?;
        drop(conn);
        preauthorize_execute(state, p, &hid).await?;
    }
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let hid = step_historial(&mut tx, &p.org_id, step_id).await?;
        let h_status = lock_historial(&mut tx, &p.org_id, &hid).await?;
        let res = load_run_resource(&mut tx, p, &hid).await?;
        can(p, Action::Execute, &res)?;
        if !matches!(h_status.as_str(), "PENDING" | "IN_PROGRESS") {
            return Err(AppError::bad_request(format!(
                "el historial está {h_status}: no se pueden cambiar sus pasos"
            )));
        }
        let (step_status, process_id): (String, String) =
            sqlx::query_as("SELECT status, process_id FROM historial_steps WHERE id = $1 FOR UPDATE")
                .bind(step_id)
                .fetch_one(&mut *tx)
                .await?;
        let (allowed_from, to, action): (&[&str], &str, &str) = match op {
            StepOp::Start => (&["PENDING"], "IN_PROGRESS", "step_started"),
            StepOp::Finish => (&["IN_PROGRESS"], "COMPLETED", "step_completed"),
            StepOp::Skip => (&["PENDING", "IN_PROGRESS"], "SKIPPED", "step_skipped"),
        };
        if !allowed_from.contains(&step_status.as_str()) {
            return Err(AppError::bad_request(format!(
                "no se puede pasar el paso de {step_status} a {to}"
            )));
        }
        sqlx::query(
            "UPDATE historial_steps SET status = $2,
               started_at = CASE WHEN $2 = 'IN_PROGRESS' THEN now() ELSE started_at END,
               finished_at = CASE WHEN $2 IN ('COMPLETED','SKIPPED') THEN now() ELSE finished_at END,
               notes = COALESCE($3, notes)
             WHERE id = $1",
        )
        .bind(step_id)
        .bind(to)
        .bind(&notes)
        .execute(&mut *tx)
        .await?;
        record(
            &mut tx,
            p,
            &hid,
            action,
            Some(serde_json::json!({ "stepId": step_id, "processId": process_id, "status": step_status })),
            Some(serde_json::json!({ "stepId": step_id, "processId": process_id, "status": to })),
            notes.as_deref(),
        )
        .await?;

        // Al iniciar el primer paso, el historial pasa a IN_PROGRESS.
        if matches!(op, StepOp::Start) && h_status == "PENDING" {
            sqlx::query(
                "UPDATE historiales SET status = 'IN_PROGRESS', started_at = COALESCE(started_at, now())
                 WHERE id = $1",
            )
            .bind(&hid)
            .execute(&mut *tx)
            .await?;
            record(
                &mut tx,
                p,
                &hid,
                "started",
                Some(serde_json::json!({ "status": "PENDING" })),
                Some(serde_json::json!({ "status": "IN_PROGRESS" })),
                Some("inicio del primer paso"),
            )
            .await?;
        }
        // Todos los pasos COMPLETED/SKIPPED → historial COMPLETED.
        if matches!(op, StepOp::Finish | StepOp::Skip) {
            let open: i64 = sqlx::query_scalar(
                "SELECT count(*) FROM historial_steps
                 WHERE historial_id = $1 AND status NOT IN ('COMPLETED','SKIPPED')",
            )
            .bind(&hid)
            .fetch_one(&mut *tx)
            .await?;
            if open == 0 {
                sqlx::query(
                    "UPDATE historiales SET status = 'COMPLETED', finished_at = now(),
                       started_at = COALESCE(started_at, now())
                     WHERE id = $1",
                )
                .bind(&hid)
                .execute(&mut *tx)
                .await?;
                record(
                    &mut tx,
                    p,
                    &hid,
                    "completed",
                    Some(serde_json::json!({ "status": h_status })),
                    Some(serde_json::json!({ "status": "COMPLETED" })),
                    Some("todos los pasos terminados u omitidos"),
                )
                .await?;
            }
        }
        let detail = load_detail(&mut tx, p, &hid).await?;
        Ok(detail)
    }
    .await;
    let detail = finish_tx(tx, r).await?;
    Ok(detail)
}

/// Paso `PENDING` → `IN_PROGRESS` (inicia el historial si estaba `PENDING`).
#[utoipa::path(
    post,
    path = "/historial/steps/{step_id}/start",
    tag = "historial",
    params(("step_id" = String, Path)),
    request_body(content = Option<StepTransition>, description = "Opcional"),
    responses((status = 200, body = HistorialDetail), (status = 400, description = "Transición no válida"), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn start_step(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(step_id): Path<String>,
    body: Option<Json<StepTransition>>,
) -> AppResult<Json<HistorialDetail>> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    Ok(Json(
        transition_step(&state, &p, &step_id, StepOp::Start, body).await?,
    ))
}

/// Paso `IN_PROGRESS` → `COMPLETED`. Si todos los pasos quedan terminados u omitidos,
/// el historial pasa a `COMPLETED`.
#[utoipa::path(
    post,
    path = "/historial/steps/{step_id}/finish",
    tag = "historial",
    params(("step_id" = String, Path)),
    request_body(content = Option<StepTransition>, description = "Opcional"),
    responses((status = 200, body = HistorialDetail), (status = 400, description = "Transición no válida"), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn finish_step(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(step_id): Path<String>,
    body: Option<Json<StepTransition>>,
) -> AppResult<Json<HistorialDetail>> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    Ok(Json(
        transition_step(&state, &p, &step_id, StepOp::Finish, body).await?,
    ))
}

/// Paso `PENDING` | `IN_PROGRESS` → `SKIPPED`.
#[utoipa::path(
    post,
    path = "/historial/steps/{step_id}/skip",
    tag = "historial",
    params(("step_id" = String, Path)),
    request_body(content = Option<StepTransition>, description = "Opcional"),
    responses((status = 200, body = HistorialDetail), (status = 400, description = "Transición no válida"), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn skip_step(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(step_id): Path<String>,
    body: Option<Json<StepTransition>>,
) -> AppResult<Json<HistorialDetail>> {
    let body = body.map(|Json(b)| b).unwrap_or_default();
    Ok(Json(
        transition_step(&state, &p, &step_id, StepOp::Skip, body).await?,
    ))
}

/// Comenta un paso (EDITOR+ que vea el historial; `CLIENT` nunca).
#[utoipa::path(
    post,
    path = "/historial/steps/{step_id}/comments",
    tag = "historial",
    params(("step_id" = String, Path)),
    request_body = NewComment,
    responses((status = 201, body = StepComment), (status = 400), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn add_comment(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(step_id): Path<String>,
    Json(body): Json<NewComment>,
) -> AppResult<(StatusCode, Json<StepComment>)> {
    let content = validate_text(Some(&body.content), MAX_COMMENT, "el comentario")?
        .ok_or_else(|| AppError::bad_request("el comentario está vacío"))?;
    let mut tx = state.pool.begin().await?;
    let hid = step_historial(&mut tx, &p.org_id, step_id.as_str()).await?;
    let res = load_resource(&mut tx, &p, &hid).await?;
    can(&p, Action::Comment, &res)?;
    let comment: StepComment = sqlx::query_as(concat!(
        "WITH c AS (INSERT INTO historial_step_comments (step_id, author_id, content)
                    VALUES ($1, $2, $3) RETURNING id, author_id, content, created_at)
         SELECT c.id, c.author_id, u.name AS author_name, c.content, ",
        ts!("c.created_at"),
        " AS created_at FROM c LEFT JOIN users u ON u.id = c.author_id"
    ))
    .bind(&step_id)
    .bind(&p.user_id)
    .bind(&content)
    .fetch_one(&mut *tx)
    .await?;
    record(
        &mut tx,
        &p,
        &hid,
        "step_commented",
        None,
        Some(serde_json::json!({ "stepId": step_id, "commentId": comment.id, "content": content })),
        None,
    )
    .await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(comment)))
}

/// Adjunta archivos pendientes propios a un paso (EDITOR+ que vea el historial).
#[utoipa::path(
    post,
    path = "/historial/steps/{step_id}/attachments",
    tag = "historial",
    params(("step_id" = String, Path)),
    request_body = AttachFiles,
    responses((status = 200, body = Vec<AttachmentView>), (status = 400), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn attach_files(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(step_id): Path<String>,
    Json(body): Json<AttachFiles>,
) -> AppResult<Json<Vec<AttachmentView>>> {
    let file_ids = validate_ids(
        &body.file_ids,
        attachments::MAX_FILES_PER_REQUEST,
        "archivos",
    )?;
    if file_ids.is_empty() {
        return Err(AppError::bad_request("no hay archivos"));
    }
    let mut tx = state.pool.begin().await?;
    let hid = step_historial(&mut tx, &p.org_id, step_id.as_str()).await?;
    let res = load_resource(&mut tx, &p, &hid).await?;
    can(&p, Action::Comment, &res)?;
    // Un paso cuyo proceso no puede leer se le muestra sin adjuntos: tampoco puede adjuntar.
    let step_process: String =
        sqlx::query_scalar("SELECT process_id FROM historial_steps WHERE id = $1")
            .bind(&step_id)
            .fetch_one(&mut *tx)
            .await?;
    let readable = ownership::process_info(&mut tx, &p.org_id, &step_process)
        .await?
        .is_some_and(|i| can(&p, Action::Read, &Resource::Process(i)).is_ok());
    if !readable {
        return Err(AppError::NotFound);
    }
    attachments::attach(&mut tx, &p, Parent::HistorialStep(&step_id), &file_ids).await?;
    record(
        &mut tx,
        &p,
        &hid,
        "step_attached",
        None,
        Some(serde_json::json!({ "stepId": step_id, "fileIds": file_ids })),
        None,
    )
    .await?;
    let list = attachments::list(&mut tx, Parent::HistorialStep(&step_id)).await?;
    tx.commit().await?;
    Ok(Json(list))
}

/// Línea de tiempo del historial: creación, transiciones, pasos, comentarios y adjuntos.
#[utoipa::path(
    get,
    path = "/historial/{id}/activity",
    tag = "historial",
    params(("id" = String, Path), TimelineQuery),
    responses((status = 200, body = TimelinePage), (status = 401), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn historial_activity(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Query(q): Query<TimelineQuery>,
) -> AppResult<Json<TimelinePage>> {
    let mut conn = state.pool.acquire().await?;
    load_resource(&mut conn, &p, &id).await?;
    Ok(Json(
        timeline::fetch(&mut conn, &p.org_id, "historial", &id, &q).await?,
    ))
}
