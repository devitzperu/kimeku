//! Flows: definiciones, versiones (historial, diff, restaurar), token del webhook,
//! ejecuciones (manual, listar, ver, cancelar) y tareas humanas.
//!
//! Permisos (`kimeku_authz`, recurso `Flow { process }`): leer = interno que ve el proceso;
//! crear/editar/activar/token = EDITOR+ que puede editar el proceso; borrar = ADMIN;
//! ejecutar/cancelar/completar tarea humana = `Execute` (EDITOR+ que ve el proceso).
//! Un flow no visible responde 404.
//!
//! Disparadores cron: se validan al guardar (`domain::flows::cron`) y su programación
//! (`flow_cron_triggers`) se sincroniza en la misma transacción al crear, editar, restaurar,
//! activar y desactivar; el planificador es `jobs::flow_scheduler`.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use kimeku_authz::{Action, Kind, Principal, Resource, Role, can};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::auth::Auth;
use crate::domain::flows::cron::{self, CronConfig};
use crate::domain::flows::diff::{CollectionDiff, diff_collection};
use crate::domain::flows::graph::{self, MAX_NAME_LEN};
use crate::domain::flows::limiter::WindowLimiter;
use crate::domain::flows::secrets;
use crate::domain::flows::store::{self, FlowRow, Lock, authorize_flow, finish_tx};
use crate::domain::flows::ts;
use crate::{AppError, AppResult, AppState};

/// Tamaño máximo de la entrada de una ejecución.
pub const MAX_INPUT_BYTES: usize = 1024 * 1024;
const MAX_NOTE_LEN: usize = 1_000;
const MAX_COMMENT_LEN: usize = 5_000;
const MAX_HUMAN_OUTPUT_BYTES: usize = 64 * 1024;
/// Cabecera con la que se envía el token del webhook.
pub const WEBHOOK_TOKEN_HEADER: &str = "X-Kimeku-Webhook-Token";
/// Ejecuciones manuales (`POST /flows/{id}/run`) por usuario y minuto (por instancia).
pub const RUN_RATE_LIMIT_PER_MIN: u32 = 30;

fn run_limiter() -> &'static WindowLimiter {
    static L: std::sync::OnceLock<WindowLimiter> = std::sync::OnceLock::new();
    L.get_or_init(|| {
        WindowLimiter::new(
            RUN_RATE_LIMIT_PER_MIN,
            std::time::Duration::from_secs(60),
            10_000,
        )
    })
}

/// Limpia el límite de ejecuciones manuales (tests).
#[cfg(feature = "test-support")]
pub fn reset_run_rate_limit() {
    run_limiter().clear();
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_flows, create_flow))
        .routes(routes!(cron_preview))
        .routes(routes!(list_all_executions))
        .routes(routes!(get_flow, update_flow, delete_flow))
        .routes(routes!(activate_flow))
        .routes(routes!(deactivate_flow))
        .routes(routes!(list_versions))
        .routes(routes!(get_version))
        .routes(routes!(diff_versions))
        .routes(routes!(restore_version))
        .routes(routes!(create_webhook_token, revoke_webhook_token))
        .routes(routes!(run_flow))
        .routes(routes!(list_executions))
        .routes(routes!(get_execution))
        .routes(routes!(cancel_execution))
        .routes(routes!(complete_human_task))
}

// ───────────────────────── tipos ─────────────────────────

/// Flow en listados.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowSummary {
    pub id: String,
    pub process_id: String,
    pub name: String,
    pub version: i32,
    pub active: bool,
    /// Tiene token de webhook configurado (el token nunca se devuelve).
    pub has_webhook: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// Flow completo (nodos y aristas en formato `@xyflow/react`).
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowDetail {
    #[serde(flatten)]
    pub summary: FlowSummary,
    #[schema(value_type = Vec<Object>)]
    pub nodes: Value,
    #[schema(value_type = Vec<Object>)]
    pub edges: Value,
    #[schema(value_type = Vec<graph::Trigger>)]
    pub triggers: Value,
    pub version_note: Option<String>,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    /// Programación de los disparadores cron (vacío si no hay).
    pub cron_schedules: Vec<CronSchedule>,
}

/// Estado de un disparador cron.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CronSchedule {
    pub expression: String,
    pub timezone: String,
    /// Próxima ejecución programada (RFC 3339); `null` si el flow está desactivado.
    pub next_run_at: Option<String>,
    /// Última ocurrencia encolada.
    pub last_scheduled_for: Option<String>,
}

impl From<FlowRow> for FlowSummary {
    fn from(f: FlowRow) -> Self {
        Self {
            id: f.id,
            process_id: f.process_id,
            name: f.name,
            version: f.version,
            active: f.active,
            has_webhook: f.has_webhook,
            created_at: f.created_at,
            updated_at: f.updated_at,
        }
    }
}

impl From<FlowRow> for FlowDetail {
    fn from(f: FlowRow) -> Self {
        let (nodes, edges, triggers) = (f.nodes.clone(), f.edges.clone(), f.triggers.clone());
        let (note, cb, ub) = (
            f.version_note.clone(),
            f.created_by.clone(),
            f.updated_by.clone(),
        );
        Self {
            summary: f.into(),
            // Los valores de cabeceras de `http_request` nunca se devuelven (ver `secrets`).
            nodes: secrets::redact_nodes(&nodes),
            edges,
            triggers,
            version_note: note,
            created_by: cb,
            updated_by: ub,
            cron_schedules: vec![],
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowList {
    pub items: Vec<FlowSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ListFlowsQuery {
    /// Filtra por proceso.
    pub process_id: Option<String>,
    /// 1-200 (por defecto 50).
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateFlow {
    pub process_id: String,
    pub name: String,
    #[schema(value_type = Vec<Object>)]
    pub nodes: Value,
    #[schema(value_type = Vec<Object>)]
    pub edges: Value,
    /// Disparadores: `{"type":"manual"}`, `{"type":"webhook"}` o
    /// `{"type":"cron","config":{"expression","timezone"}}` (máx. 10).
    #[serde(default)]
    #[schema(value_type = Option<Vec<graph::Trigger>>)]
    pub triggers: Value,
    pub note: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateFlow {
    pub name: String,
    #[schema(value_type = Vec<Object>)]
    pub nodes: Value,
    #[schema(value_type = Vec<Object>)]
    pub edges: Value,
    /// Disparadores: `{"type":"manual"}`, `{"type":"webhook"}` o
    /// `{"type":"cron","config":{"expression","timezone"}}` (máx. 10).
    #[serde(default)]
    #[schema(value_type = Option<Vec<graph::Trigger>>)]
    pub triggers: Value,
    /// Nota del cambio (queda en el historial de versiones).
    pub note: Option<String>,
    /// Si se indica y no coincide con la versión actual, responde 409 (edición concurrente).
    pub expected_version: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionSummary {
    pub version: i32,
    pub name: String,
    pub note: Option<String>,
    pub edited_by: Option<String>,
    pub created_at: String,
    /// Es la versión vigente.
    pub current: bool,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionDetail {
    #[serde(flatten)]
    pub summary: VersionSummary,
    #[schema(value_type = Vec<Object>)]
    pub nodes: Value,
    #[schema(value_type = Vec<Object>)]
    pub edges: Value,
    #[schema(value_type = Vec<Object>)]
    pub triggers: Value,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct DiffQuery {
    /// Versión de origen.
    pub from: i32,
    /// Versión de destino (por defecto, la actual).
    pub to: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FlowDiff {
    pub from: i32,
    pub to: i32,
    pub name_changed: bool,
    pub triggers_changed: bool,
    pub nodes: CollectionDiff,
    pub edges: CollectionDiff,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RestoreRequest {
    pub note: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WebhookToken {
    /// Se muestra **una sola vez**; en la BD solo queda su SHA-256.
    pub token: String,
    pub url: String,
    /// Cabecera en la que se debe enviar el token.
    pub header: String,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RunRequest {
    /// Entrada de la ejecución (máx. 1 MiB).
    #[serde(default)]
    pub input: Option<Value>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionCreated {
    pub execution_id: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionSummary {
    pub id: String,
    pub flow_id: String,
    pub flow_version: i32,
    /// PENDING | RUNNING | WAITING_INPUT | COMPLETED | FAILED | CANCELLED
    pub status: String,
    /// manual | api | webhook | cron
    pub triggered_by: String,
    pub triggered_by_user: Option<String>,
    pub error: Option<String>,
    pub attempts: i32,
    pub run_after: String,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
    pub created_at: String,
    /// Ocurrencia cron que la originó (solo `triggeredBy = cron`).
    pub scheduled_for: Option<String>,
}

/// Ejecución en la lista global, con el flow y el proceso.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionListItem {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub summary: ExecutionSummary,
    pub flow_name: String,
    pub process_id: String,
    pub process_title: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct GlobalExecutionList {
    pub items: Vec<ExecutionListItem>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ListAllExecutionsQuery {
    /// PENDING | RUNNING | WAITING_INPUT | COMPLETED | FAILED | CANCELLED
    pub status: Option<String>,
    pub flow_id: Option<String>,
    pub process_id: Option<String>,
    /// 1-200 (por defecto 50).
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CronPreview {
    /// Expresión normalizada.
    pub expression: String,
    pub timezone: String,
    /// Las 3 próximas ejecuciones (RFC 3339, UTC).
    pub next_runs: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct NodeExecution {
    pub id: String,
    pub node_id: String,
    pub node_type: String,
    /// PENDING | RUNNING | COMPLETED | FAILED | SKIPPED | WAITING_INPUT
    pub status: String,
    pub input: Option<Value>,
    pub output: Option<Value>,
    pub error: Option<String>,
    pub attempt: i32,
    pub completed_by: Option<String>,
    pub started_at: Option<String>,
    pub finished_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionDetail {
    #[serde(flatten)]
    pub summary: ExecutionSummary,
    pub input: Option<Value>,
    pub output: Option<Value>,
    /// Un registro por nodo e intento, en orden de ejecución.
    pub nodes: Vec<NodeExecution>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionList {
    pub items: Vec<ExecutionSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ListExecutionsQuery {
    pub status: Option<String>,
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema, Default)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CompleteHumanTask {
    /// Datos que aporta la persona (máx. 64 KiB); quedan en `nodes.<id>.output`.
    #[serde(default)]
    pub output: Option<Value>,
    pub comment: Option<String>,
}

type VersionListRow = (i32, String, Option<String>, Option<String>, String);
type VersionRow = (
    String,
    Option<String>,
    Option<String>,
    String,
    Value,
    Value,
    Value,
);

// ───────────────────────── validación ─────────────────────────

fn clean_name(name: &str) -> AppResult<String> {
    let n = name.trim();
    if n.is_empty() || n.chars().count() > MAX_NAME_LEN {
        return Err(AppError::bad_request(format!(
            "el nombre es obligatorio (máx. {MAX_NAME_LEN} caracteres)"
        )));
    }
    Ok(n.to_string())
}

fn clean_note(note: Option<String>) -> AppResult<Option<String>> {
    match note.map(|s| s.trim().to_string()).filter(|s| !s.is_empty()) {
        Some(s) if s.chars().count() > MAX_NOTE_LEN => Err(AppError::bad_request(format!(
            "la nota admite como máximo {MAX_NOTE_LEN} caracteres"
        ))),
        other => Ok(other),
    }
}

fn parse_graph(nodes: &Value, edges: &Value, triggers: &Value) -> AppResult<graph::Graph> {
    graph::parse(nodes, edges, triggers).map_err(|e| AppError::BadRequest(e.0))
}

fn page_limit(limit: Option<i64>) -> i64 {
    limit.unwrap_or(50).clamp(1, 200)
}

fn change_summary(before: &FlowRow, g: &graph::Graph, name: &str) -> (Value, bool) {
    let nodes = diff_collection(&before.nodes, &g.nodes_json());
    let edges = diff_collection(&before.edges, &g.edges_json());
    let triggers_changed = before.triggers != g.triggers_json();
    let name_changed = before.name != name;
    let changed = name_changed || triggers_changed || !nodes.is_empty() || !edges.is_empty();
    (
        json!({
            "nodes": nodes.counts(),
            "edges": edges.counts(),
            "nameChanged": name_changed,
            "triggersChanged": triggers_changed,
        }),
        changed,
    )
}

/// Detalle del flow con la programación de sus disparadores cron.
async fn detail(conn: &mut sqlx::PgConnection, flow: FlowRow) -> AppResult<FlowDetail> {
    let schedules: Vec<CronSchedule> = sqlx::query_as(concat!(
        "SELECT expression, timezone, ",
        ts!("next_run_at"),
        " AS next_run_at, ",
        ts!("last_scheduled_for"),
        " AS last_scheduled_for FROM flow_cron_triggers WHERE flow_id = $1 ORDER BY created_at, trigger_key"
    ))
    .bind(&flow.id)
    .fetch_all(conn)
    .await?;
    let mut d: FlowDetail = flow.into();
    d.cron_schedules = schedules;
    Ok(d)
}

// ───────────────────────── definiciones ─────────────────────────

#[utoipa::path(
    get, path = "/flows", tag = "flows",
    params(ListFlowsQuery),
    responses((status = 200, body = FlowList), (status = 401), (status = 403))
)]
async fn list_flows(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ListFlowsQuery>,
) -> AppResult<Json<FlowList>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Flow,
        },
    )?;
    let limit = page_limit(q.limit);
    let sql = format!(
        "SELECT {} FROM flow_definitions f JOIN processes p ON p.id = f.process_id AND p.org_id = f.org_id
         WHERE f.org_id = $1
           AND ($2::text IS NULL OR f.process_id = $2)
           AND ($3::text IS NULL OR f.id < $3)
           AND ($4::bool
                OR NOT EXISTS (SELECT 1 FROM process_areas pa WHERE pa.process_id = f.process_id)
                OR EXISTS (SELECT 1 FROM process_areas pa WHERE pa.process_id = f.process_id AND pa.area_id = ANY($5))
                OR p.created_by = $6)
         ORDER BY f.id DESC LIMIT $7",
        store::FLOW_COLUMNS
    );
    let rows: Vec<FlowRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&p.org_id)
        .bind(&q.process_id)
        .bind(&q.cursor)
        .bind(p.is_admin())
        .bind(&p.area_ids)
        .bind(&p.user_id)
        .bind(limit + 1)
        .fetch_all(&state.pool)
        .await?;
    let mut items: Vec<FlowSummary> = rows.into_iter().map(Into::into).collect();
    let next_cursor = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|f| f.id.clone())
    } else {
        None
    };
    Ok(Json(FlowList { items, next_cursor }))
}

#[utoipa::path(
    post, path = "/flows", tag = "flows",
    request_body = CreateFlow,
    responses((status = 201, body = FlowDetail), (status = 400), (status = 401), (status = 403), (status = 404))
)]
async fn create_flow(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(body): Json<CreateFlow>,
) -> AppResult<(StatusCode, Json<FlowDetail>)> {
    let name = clean_name(&body.name)?;
    let note = clean_note(body.note)?;
    let mut g = parse_graph(&body.nodes, &body.edges, &body.triggers)?;
    secrets::seal_from_client(&state.keyring, &mut g, None)?;
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let info = store::load_process_info(&mut tx, &p.org_id, &body.process_id)
            .await?
            .ok_or(AppError::NotFound)?;
        if can(&p, Action::Read, &Resource::Process(info.clone())).is_err() {
            return Err(AppError::NotFound);
        }
        can(&p, Action::Create, &Resource::Flow { process: info })?;
        let id: String = sqlx::query_scalar(
            "INSERT INTO flow_definitions (org_id, process_id, name, nodes, edges, triggers, version_note, created_by, updated_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $8) RETURNING id",
        )
        .bind(&p.org_id)
        .bind(&body.process_id)
        .bind(&name)
        .bind(g.nodes_json())
        .bind(g.edges_json())
        .bind(g.triggers_json())
        .bind(&note)
        .bind(&p.user_id)
        .fetch_one(&mut *tx)
        .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "flow",
                entity_id: &id,
                action: "created",
                before: None,
                after: Some(json!({
                    "name": name, "processId": body.process_id, "version": 1,
                    "nodes": g.nodes.len(), "edges": g.edges.len(),
                })),
                reason: note.as_deref(),
            },
        )
        .await?;
        store::sync_cron_triggers(&mut tx, &id, jiff::Timestamp::now()).await?;
        let flow = store::load_flow(&mut tx, &p.org_id, &id, Lock::None)
            .await?
            .ok_or(AppError::NotFound)?;
        Ok((StatusCode::CREATED, Json(detail(&mut tx, flow).await?)))
    }
    .await;
    finish_tx(tx, r).await
}

#[utoipa::path(
    get, path = "/flows/{id}", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    responses((status = 200, body = FlowDetail), (status = 401), (status = 404))
)]
async fn get_flow(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<FlowDetail>> {
    let mut conn = state.pool.acquire().await?;
    let (flow, _) = authorize_flow(&mut conn, &p, &id, Action::Read, Lock::None).await?;
    Ok(Json(detail(&mut conn, flow).await?))
}

/// Aplica un nuevo contenido: guarda la versión actual en el historial y crea la siguiente.
#[allow(clippy::too_many_arguments)]
async fn apply_new_version(
    tx: &mut sqlx::PgConnection,
    p: &Principal,
    flow: &FlowRow,
    name: &str,
    g: &graph::Graph,
    note: Option<&str>,
    action: &str,
    extra: Value,
) -> AppResult<()> {
    let (summary, _) = change_summary(flow, g, name);
    store::ensure_version_snapshot(&mut *tx, &flow.id).await?;
    sqlx::query(
        "UPDATE flow_definitions
            SET name = $2, nodes = $3, edges = $4, triggers = $5, version = version + 1,
                version_note = $6, updated_by = $7
          WHERE id = $1",
    )
    .bind(&flow.id)
    .bind(name)
    .bind(g.nodes_json())
    .bind(g.edges_json())
    .bind(g.triggers_json())
    .bind(note)
    .bind(&p.user_id)
    .execute(&mut *tx)
    .await?;
    let mut after = json!({"version": flow.version + 1, "name": name, "changes": summary});
    if let (Value::Object(a), Value::Object(e)) = (&mut after, extra) {
        a.extend(e);
    }
    activity::record(
        tx,
        p,
        Entry {
            entity_type: "flow",
            entity_id: &flow.id,
            action,
            before: Some(json!({"version": flow.version, "name": flow.name})),
            after: Some(after),
            reason: note,
        },
    )
    .await?;
    Ok(())
}

#[utoipa::path(
    put, path = "/flows/{id}", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    request_body = UpdateFlow,
    responses((status = 200, body = FlowDetail), (status = 400), (status = 401), (status = 403), (status = 404), (status = 409))
)]
async fn update_flow(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Json(body): Json<UpdateFlow>,
) -> AppResult<Json<FlowDetail>> {
    let name = clean_name(&body.name)?;
    let note = clean_note(body.note)?;
    let mut g = parse_graph(&body.nodes, &body.edges, &body.triggers)?;
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (flow, _) = authorize_flow(&mut tx, &p, &id, Action::Update, Lock::Update).await?;
        if body.expected_version.is_some_and(|v| v != flow.version) {
            return Err(AppError::Conflict(format!(
                "el flow cambió (versión actual {})",
                flow.version
            )));
        }
        // Cifra los valores nuevos; los ocultos (`••••••`) conservan el valor guardado.
        secrets::seal_from_client(&state.keyring, &mut g, Some(&flow.nodes))?;
        let (_, changed) = change_summary(&flow, &g, &name);
        if changed {
            apply_new_version(
                &mut tx,
                &p,
                &flow,
                &name,
                &g,
                note.as_deref(),
                "updated",
                json!({}),
            )
            .await?;
            store::sync_cron_triggers(&mut tx, &id, jiff::Timestamp::now()).await?;
        }
        let flow = store::load_flow(&mut tx, &p.org_id, &id, Lock::None)
            .await?
            .ok_or(AppError::NotFound)?;
        Ok(Json(detail(&mut tx, flow).await?))
    }
    .await;
    finish_tx(tx, r).await
}

#[utoipa::path(
    delete, path = "/flows/{id}", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    responses((status = 204), (status = 401), (status = 403), (status = 404))
)]
async fn delete_flow(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (flow, _) = authorize_flow(&mut tx, &p, &id, Action::Delete, Lock::Update).await?;
        sqlx::query("DELETE FROM flow_definitions WHERE id = $1 AND org_id = $2")
            .bind(&id)
            .bind(&p.org_id)
            .execute(&mut *tx)
            .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "flow",
                entity_id: &id,
                action: "deleted",
                before: Some(json!({
                    "name": flow.name, "processId": flow.process_id, "version": flow.version,
                    "nodes": secrets::redact_nodes(&flow.nodes), "edges": flow.edges,
                })),
                after: None,
                reason: None,
            },
        )
        .await?;
        Ok(StatusCode::NO_CONTENT)
    }
    .await;
    finish_tx(tx, r).await
}

async fn set_active(
    state: &AppState,
    p: &Principal,
    id: &str,
    active: bool,
) -> AppResult<FlowDetail> {
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (flow, _) = authorize_flow(&mut tx, p, id, Action::Update, Lock::Update).await?;
        if flow.active != active {
            sqlx::query("UPDATE flow_definitions SET active = $2, updated_by = $3 WHERE id = $1")
                .bind(id)
                .bind(active)
                .bind(&p.user_id)
                .execute(&mut *tx)
                .await?;
            activity::record(
                &mut tx,
                p,
                Entry {
                    entity_type: "flow",
                    entity_id: id,
                    action: if active { "activated" } else { "deactivated" },
                    before: Some(json!({"active": flow.active})),
                    after: Some(json!({"active": active})),
                    reason: None,
                },
            )
            .await?;
            store::sync_cron_triggers(&mut tx, id, jiff::Timestamp::now()).await?;
        }
        let flow = store::load_flow(&mut tx, &p.org_id, id, Lock::None)
            .await?
            .ok_or(AppError::NotFound)?;
        detail(&mut tx, flow).await
    }
    .await;
    finish_tx(tx, r).await
}

#[utoipa::path(
    post, path = "/flows/{id}/activate", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    responses((status = 200, body = FlowDetail), (status = 401), (status = 403), (status = 404))
)]
async fn activate_flow(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<FlowDetail>> {
    Ok(Json(set_active(&state, &p, &id, true).await?))
}

#[utoipa::path(
    post, path = "/flows/{id}/deactivate", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    responses((status = 200, body = FlowDetail), (status = 401), (status = 403), (status = 404))
)]
async fn deactivate_flow(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<FlowDetail>> {
    Ok(Json(set_active(&state, &p, &id, false).await?))
}

// ───────────────────────── versiones ─────────────────────────

#[utoipa::path(
    get, path = "/flows/{id}/versions", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    responses((status = 200, body = Vec<VersionSummary>), (status = 401), (status = 404))
)]
async fn list_versions(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<VersionSummary>>> {
    let mut conn = state.pool.acquire().await?;
    let (flow, _) = authorize_flow(&mut conn, &p, &id, Action::Read, Lock::None).await?;
    let rows: Vec<VersionListRow> = sqlx::query_as(concat!(
        "SELECT version, name, note, edited_by, ",
        ts!("created_at"),
        " FROM flow_versions WHERE flow_id = $1 AND version <> $2 ORDER BY version DESC"
    ))
    .bind(&id)
    .bind(flow.version)
    .fetch_all(&mut *conn)
    .await?;
    let mut out = vec![VersionSummary {
        version: flow.version,
        name: flow.name.clone(),
        note: flow.version_note.clone(),
        edited_by: flow.updated_by.clone().or(flow.created_by.clone()),
        created_at: flow.updated_at.clone(),
        current: true,
    }];
    out.extend(
        rows.into_iter().map(
            |(version, name, note, edited_by, created_at)| VersionSummary {
                version,
                name,
                note,
                edited_by,
                created_at,
                current: false,
            },
        ),
    );
    Ok(Json(out))
}

/// Contenido de una versión (la actual sale de la definición).
async fn load_version(
    conn: &mut sqlx::PgConnection,
    flow: &FlowRow,
    version: i32,
) -> AppResult<VersionDetail> {
    if version == flow.version {
        return Ok(VersionDetail {
            summary: VersionSummary {
                version,
                name: flow.name.clone(),
                note: flow.version_note.clone(),
                edited_by: flow.updated_by.clone().or(flow.created_by.clone()),
                created_at: flow.updated_at.clone(),
                current: true,
            },
            nodes: flow.nodes.clone(),
            edges: flow.edges.clone(),
            triggers: flow.triggers.clone(),
        });
    }
    let row: Option<VersionRow> = sqlx::query_as(concat!(
        "SELECT name, note, edited_by, ",
        ts!("created_at"),
        ", nodes, edges, triggers FROM flow_versions WHERE flow_id = $1 AND version = $2"
    ))
    .bind(&flow.id)
    .bind(version)
    .fetch_optional(conn)
    .await?;
    let (name, note, edited_by, created_at, nodes, edges, triggers) =
        row.ok_or(AppError::NotFound)?;
    Ok(VersionDetail {
        summary: VersionSummary {
            version,
            name,
            note,
            edited_by,
            created_at,
            current: false,
        },
        nodes,
        edges,
        triggers,
    })
}

#[utoipa::path(
    get, path = "/flows/{id}/versions/{version}", tag = "flows",
    params(("id" = String, Path, description = "Id del flow"), ("version" = i32, Path, description = "Número de versión")),
    responses((status = 200, body = VersionDetail), (status = 401), (status = 404))
)]
async fn get_version(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, version)): Path<(String, i32)>,
) -> AppResult<Json<VersionDetail>> {
    let mut conn = state.pool.acquire().await?;
    let (flow, _) = authorize_flow(&mut conn, &p, &id, Action::Read, Lock::None).await?;
    let mut v = load_version(&mut conn, &flow, version).await?;
    v.nodes = secrets::redact_nodes(&v.nodes);
    Ok(Json(v))
}

#[utoipa::path(
    get, path = "/flows/{id}/diff", tag = "flows",
    params(("id" = String, Path, description = "Id del flow"), DiffQuery),
    responses((status = 200, body = FlowDiff), (status = 401), (status = 404))
)]
async fn diff_versions(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Query(q): Query<DiffQuery>,
) -> AppResult<Json<FlowDiff>> {
    let mut conn = state.pool.acquire().await?;
    let (flow, _) = authorize_flow(&mut conn, &p, &id, Action::Read, Lock::None).await?;
    let to = q.to.unwrap_or(flow.version);
    let a = load_version(&mut conn, &flow, q.from).await?;
    let b = load_version(&mut conn, &flow, to).await?;
    // Se compara la forma guardada (un secreto cambiado cuenta como cambio) y luego se
    // ocultan los valores de cabeceras.
    let mut nodes = diff_collection(&a.nodes, &b.nodes);
    for v in nodes.added.iter_mut().chain(nodes.removed.iter_mut()) {
        *v = secrets::redact_node_value(v);
    }
    for c in &mut nodes.changed {
        c.before = secrets::redact_node_value(&c.before);
        c.after = secrets::redact_node_value(&c.after);
    }
    Ok(Json(FlowDiff {
        from: q.from,
        to,
        name_changed: a.summary.name != b.summary.name,
        triggers_changed: a.triggers != b.triggers,
        nodes,
        edges: diff_collection(&a.edges, &b.edges),
    }))
}

#[utoipa::path(
    post, path = "/flows/{id}/versions/{version}/restore", tag = "flows",
    params(("id" = String, Path, description = "Id del flow"), ("version" = i32, Path, description = "Versión a restaurar")),
    request_body(content = Option<RestoreRequest>),
    responses((status = 200, body = FlowDetail), (status = 400), (status = 401), (status = 403), (status = 404))
)]
async fn restore_version(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, version)): Path<(String, i32)>,
    body: Option<Json<RestoreRequest>>,
) -> AppResult<Json<FlowDetail>> {
    let body = body.map(|b| b.0).unwrap_or_default();
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (flow, _) = authorize_flow(&mut tx, &p, &id, Action::Update, Lock::Update).await?;
        if version == flow.version {
            return Err(AppError::bad_request("esa ya es la versión actual"));
        }
        let v = load_version(&mut tx, &flow, version).await?;
        let g = parse_graph(&v.nodes, &v.edges, &v.triggers)?;
        let note = clean_note(body.note)?
            .unwrap_or_else(|| format!("Restaurada desde la versión {version}"));
        apply_new_version(
            &mut tx,
            &p,
            &flow,
            &v.summary.name,
            &g,
            Some(&note),
            "restored",
            json!({"restoredFrom": version}),
        )
        .await?;
        store::sync_cron_triggers(&mut tx, &id, jiff::Timestamp::now()).await?;
        let flow = store::load_flow(&mut tx, &p.org_id, &id, Lock::None)
            .await?
            .ok_or(AppError::NotFound)?;
        Ok(Json(detail(&mut tx, flow).await?))
    }
    .await;
    finish_tx(tx, r).await
}

// ───────────────────────── token del webhook ─────────────────────────

#[utoipa::path(
    post, path = "/flows/{id}/webhook-token", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    responses((status = 201, body = WebhookToken), (status = 401), (status = 403), (status = 404))
)]
async fn create_webhook_token(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<(StatusCode, Json<WebhookToken>)> {
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (flow, _) = authorize_flow(&mut tx, &p, &id, Action::Update, Lock::Update).await?;
        let mut raw = [0u8; 32];
        kimeku_core::crypto::fill_random(&mut raw);
        let token = format!("kmkwh_{}", URL_SAFE_NO_PAD.encode(raw));
        let hash = kimeku_core::crypto::sha256(token.as_bytes());
        sqlx::query(
            "UPDATE flow_definitions SET webhook_token_hash = $2, updated_by = $3 WHERE id = $1",
        )
        .bind(&id)
        .bind(hash.as_slice())
        .bind(&p.user_id)
        .execute(&mut *tx)
        .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "flow",
                entity_id: &id,
                action: if flow.has_webhook {
                    "webhook_token_rotated"
                } else {
                    "webhook_token_created"
                },
                before: None,
                after: None,
                reason: None,
            },
        )
        .await?;
        let url = format!(
            "{}/api/webhooks/flows/{id}",
            state.config.public_url.trim_end_matches('/')
        );
        Ok((
            StatusCode::CREATED,
            Json(WebhookToken {
                token,
                url,
                header: WEBHOOK_TOKEN_HEADER.into(),
            }),
        ))
    }
    .await;
    finish_tx(tx, r).await
}

#[utoipa::path(
    delete, path = "/flows/{id}/webhook-token", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    responses((status = 204), (status = 401), (status = 403), (status = 404))
)]
async fn revoke_webhook_token(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (flow, _) = authorize_flow(&mut tx, &p, &id, Action::Update, Lock::Update).await?;
        if flow.has_webhook {
            sqlx::query(
                "UPDATE flow_definitions SET webhook_token_hash = NULL, updated_by = $2 WHERE id = $1",
            )
            .bind(&id)
            .bind(&p.user_id)
            .execute(&mut *tx)
            .await?;
            activity::record(
                &mut tx,
                &p,
                Entry {
                    entity_type: "flow",
                    entity_id: &id,
                    action: "webhook_token_revoked",
                    before: None,
                    after: None,
                    reason: None,
                },
            )
            .await?;
        }
        Ok(StatusCode::NO_CONTENT)
    }
    .await;
    finish_tx(tx, r).await
}

// ───────────────────────── ejecuciones ─────────────────────────

#[utoipa::path(
    post, path = "/flows/{id}/run", tag = "flows",
    params(("id" = String, Path, description = "Id del flow")),
    request_body(content = Option<RunRequest>),
    responses((status = 202, body = ExecutionCreated), (status = 400), (status = 401), (status = 403), (status = 404), (status = 409))
)]
async fn run_flow(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    body: Option<Json<RunRequest>>,
) -> AppResult<(StatusCode, Json<ExecutionCreated>)> {
    let input = body.and_then(|b| b.0.input).unwrap_or(Value::Null);
    if input.to_string().len() > MAX_INPUT_BYTES {
        return Err(AppError::PayloadTooLarge);
    }
    if !run_limiter().hit(&format!("{}:{}", p.org_id, p.user_id)) {
        return Err(AppError::TooManyRequests);
    }
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (flow, _) = authorize_flow(&mut tx, &p, &id, Action::Execute, Lock::Share).await?;
        if !flow.active {
            return Err(AppError::Conflict("el flow está desactivado".into()));
        }
        let triggered_by = if p.api_key_id.is_some() {
            "api"
        } else {
            "manual"
        };
        let exec_id = store::enqueue(&mut tx, &flow, triggered_by, Some(&p.user_id), input).await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "flow_execution",
                entity_id: &exec_id,
                action: "created",
                before: None,
                after: Some(json!({
                    "flowId": flow.id, "flowVersion": flow.version, "triggeredBy": triggered_by,
                })),
                reason: None,
            },
        )
        .await?;
        Ok((
            StatusCode::ACCEPTED,
            Json(ExecutionCreated {
                execution_id: exec_id,
            }),
        ))
    }
    .await;
    finish_tx(tx, r).await
}

const EXEC_COLUMNS: &str = concat!(
    "id, flow_id, flow_version, status, triggered_by, triggered_by_user, error, attempts, ",
    ts!("run_after"),
    " AS run_after, ",
    ts!("started_at"),
    " AS started_at, ",
    ts!("finished_at"),
    " AS finished_at, ",
    ts!("created_at"),
    " AS created_at, ",
    ts!("scheduled_for"),
    " AS scheduled_for"
);

/// Igual que [`EXEC_COLUMNS`] con el alias `e` (consultas con JOIN).
const EXEC_COLUMNS_E: &str = concat!(
    "e.id, e.flow_id, e.flow_version, e.status, e.triggered_by, e.triggered_by_user, e.error, e.attempts, ",
    ts!("e.run_after"),
    " AS run_after, ",
    ts!("e.started_at"),
    " AS started_at, ",
    ts!("e.finished_at"),
    " AS finished_at, ",
    ts!("e.created_at"),
    " AS created_at, ",
    ts!("e.scheduled_for"),
    " AS scheduled_for"
);

const VALID_EXEC_STATUS: &[&str] = &[
    "PENDING",
    "RUNNING",
    "WAITING_INPUT",
    "COMPLETED",
    "FAILED",
    "CANCELLED",
];

#[utoipa::path(
    get, path = "/flows/{id}/executions", tag = "flows",
    params(("id" = String, Path, description = "Id del flow"), ListExecutionsQuery),
    responses((status = 200, body = ExecutionList), (status = 400), (status = 401), (status = 404))
)]
async fn list_executions(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Query(q): Query<ListExecutionsQuery>,
) -> AppResult<Json<ExecutionList>> {
    if let Some(s) = &q.status
        && !VALID_EXEC_STATUS.contains(&s.as_str())
    {
        return Err(AppError::bad_request("estado no válido"));
    }
    let mut conn = state.pool.acquire().await?;
    authorize_flow(&mut conn, &p, &id, Action::Read, Lock::None).await?;
    let limit = page_limit(q.limit);
    let sql = format!(
        "SELECT {EXEC_COLUMNS} FROM flow_executions
          WHERE flow_id = $1 AND org_id = $2
            AND ($3::text IS NULL OR status = $3)
            AND ($4::text IS NULL OR id < $4)
          ORDER BY id DESC LIMIT $5"
    );
    let mut items: Vec<ExecutionSummary> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&id)
        .bind(&p.org_id)
        .bind(&q.status)
        .bind(&q.cursor)
        .bind(limit + 1)
        .fetch_all(&mut *conn)
        .await?;
    let next_cursor = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|e| e.id.clone())
    } else {
        None
    };
    Ok(Json(ExecutionList { items, next_cursor }))
}

/// Ejecuciones de todos los flows que el usuario puede leer. La autorización está en la
/// consulta y replica `can(Read, Flow)`: interno (no `CLIENT`) de la organización y proceso
/// visible (ADMIN, proceso sin áreas, miembro de alguna de sus áreas o autor del proceso).
#[utoipa::path(
    get, path = "/flow-executions", tag = "flows",
    params(ListAllExecutionsQuery),
    responses((status = 200, body = GlobalExecutionList), (status = 400), (status = 401), (status = 403))
)]
async fn list_all_executions(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ListAllExecutionsQuery>,
) -> AppResult<Json<GlobalExecutionList>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Flow,
        },
    )?;
    if let Some(s) = &q.status
        && !VALID_EXEC_STATUS.contains(&s.as_str())
    {
        return Err(AppError::bad_request("estado no válido"));
    }
    let limit = page_limit(q.limit);
    let sql = format!(
        "SELECT {EXEC_COLUMNS_E}, f.name AS flow_name, f.process_id, p.title AS process_title
           FROM flow_executions e
           JOIN flow_definitions f ON f.id = e.flow_id AND f.org_id = e.org_id
           JOIN processes p ON p.id = f.process_id AND p.org_id = f.org_id
          WHERE e.org_id = $1
            AND $2::bool
            AND ($3::text IS NULL OR e.status = $3)
            AND ($4::text IS NULL OR e.flow_id = $4)
            AND ($5::text IS NULL OR f.process_id = $5)
            AND ($6::text IS NULL OR e.id < $6)
            AND ($7::bool
                 OR NOT EXISTS (SELECT 1 FROM process_areas pa WHERE pa.process_id = f.process_id)
                 OR EXISTS (SELECT 1 FROM process_areas pa WHERE pa.process_id = f.process_id AND pa.area_id = ANY($8))
                 OR p.created_by = $9)
          ORDER BY e.id DESC LIMIT $10"
    );
    let mut items: Vec<ExecutionListItem> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&p.org_id)
        .bind(p.role.is_internal())
        .bind(&q.status)
        .bind(&q.flow_id)
        .bind(&q.process_id)
        .bind(&q.cursor)
        .bind(p.is_admin())
        .bind(&p.area_ids)
        .bind(&p.user_id)
        .bind(limit + 1)
        .fetch_all(&state.pool)
        .await?;
    let next_cursor = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|e| e.summary.id.clone())
    } else {
        None
    };
    Ok(Json(GlobalExecutionList { items, next_cursor }))
}

/// Valida una expresión cron y devuelve sus 3 próximas ejecuciones (no guarda nada).
#[utoipa::path(
    post, path = "/flows/cron-preview", tag = "flows",
    request_body = CronConfig,
    responses((status = 200, body = CronPreview), (status = 400), (status = 401), (status = 403))
)]
async fn cron_preview(Auth(p): Auth, Json(body): Json<CronConfig>) -> AppResult<Json<CronPreview>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Flow,
        },
    )?;
    let s = cron::parse(&body.expression, &body.timezone).map_err(AppError::BadRequest)?;
    let next_runs = s
        .next_runs(jiff::Timestamp::now(), 3)
        .into_iter()
        .map(cron::rfc3339)
        .collect();
    Ok(Json(CronPreview {
        expression: s.expression,
        timezone: s.timezone,
        next_runs,
    }))
}

/// Carga una ejecución y verifica `action` sobre su flow (404 si no es visible).
async fn authorize_execution(
    conn: &mut sqlx::PgConnection,
    p: &Principal,
    exec_id: &str,
    action: Action,
    lock: bool,
) -> AppResult<(ExecutionSummary, FlowRow)> {
    let sql = format!(
        "SELECT {EXEC_COLUMNS} FROM flow_executions WHERE id = $1 AND org_id = $2{}",
        if lock { " FOR UPDATE" } else { "" }
    );
    let exec: ExecutionSummary = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(exec_id)
        .bind(&p.org_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(AppError::NotFound)?;
    let (flow, _) = authorize_flow(conn, p, &exec.flow_id, action, Lock::None).await?;
    Ok((exec, flow))
}

#[utoipa::path(
    get, path = "/flow-executions/{id}", tag = "flows",
    params(("id" = String, Path, description = "Id de la ejecución")),
    responses((status = 200, body = ExecutionDetail), (status = 401), (status = 404))
)]
async fn get_execution(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<ExecutionDetail>> {
    let mut conn = state.pool.acquire().await?;
    let (summary, _) = authorize_execution(&mut conn, &p, &id, Action::Read, false).await?;
    let (input, output): (Option<Value>, Option<Value>) =
        sqlx::query_as("SELECT input, output FROM flow_executions WHERE id = $1")
            .bind(&id)
            .fetch_one(&mut *conn)
            .await?;
    let nodes: Vec<NodeExecution> = sqlx::query_as(concat!(
        "SELECT id, node_id, node_type, status, input, output, error, attempt, completed_by, ",
        ts!("started_at"),
        " AS started_at, ",
        ts!("finished_at"),
        " AS finished_at FROM flow_node_executions WHERE execution_id = $1
         ORDER BY started_at NULLS LAST, id"
    ))
    .bind(&id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(ExecutionDetail {
        summary,
        input,
        output,
        nodes,
    }))
}

#[utoipa::path(
    post, path = "/flow-executions/{id}/cancel", tag = "flows",
    params(("id" = String, Path, description = "Id de la ejecución")),
    responses((status = 200, body = ExecutionSummary), (status = 401), (status = 403), (status = 404), (status = 409))
)]
async fn cancel_execution(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<ExecutionSummary>> {
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (exec, flow) = authorize_execution(&mut tx, &p, &id, Action::Execute, true).await?;
        if !matches!(
            exec.status.as_str(),
            "PENDING" | "RUNNING" | "WAITING_INPUT"
        ) {
            return Err(AppError::Conflict(format!(
                "la ejecución ya terminó ({})",
                exec.status
            )));
        }
        sqlx::query(
            "UPDATE flow_executions SET status = 'CANCELLED', finished_at = now(),
                    locked_by = NULL, locked_until = NULL
              WHERE id = $1",
        )
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE flow_node_executions SET status = 'SKIPPED', error = 'ejecución cancelada', finished_at = now()
              WHERE execution_id = $1 AND status IN ('PENDING','RUNNING','WAITING_INPUT')",
        )
        .bind(&id)
        .execute(&mut *tx)
        .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "flow_execution",
                entity_id: &id,
                action: "execution_cancelled",
                before: Some(json!({"status": exec.status})),
                after: Some(json!({"status": "CANCELLED", "flowId": flow.id})),
                reason: None,
            },
        )
        .await?;
        let (exec, _) = authorize_execution(&mut tx, &p, &id, Action::Read, false).await?;
        Ok(Json(exec))
    }
    .await;
    finish_tx(tx, r).await
}

#[utoipa::path(
    post, path = "/flow-executions/{id}/nodes/{node_id}/complete", tag = "flows",
    params(("id" = String, Path, description = "Id de la ejecución"), ("node_id" = String, Path, description = "Id del nodo human_task")),
    request_body(content = Option<CompleteHumanTask>),
    responses((status = 200, body = ExecutionSummary), (status = 400), (status = 401), (status = 403), (status = 404), (status = 409))
)]
async fn complete_human_task(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, node_id)): Path<(String, String)>,
    body: Option<Json<CompleteHumanTask>>,
) -> AppResult<Json<ExecutionSummary>> {
    let body = body.map(|b| b.0).unwrap_or_default();
    let comment = match body
        .comment
        .map(|c| c.trim().to_string())
        .filter(|c| !c.is_empty())
    {
        Some(c) if c.chars().count() > MAX_COMMENT_LEN => {
            return Err(AppError::bad_request(format!(
                "el comentario admite como máximo {MAX_COMMENT_LEN} caracteres"
            )));
        }
        other => other,
    };
    let output = body.output.unwrap_or(Value::Null);
    if output.to_string().len() > MAX_HUMAN_OUTPUT_BYTES {
        return Err(AppError::PayloadTooLarge);
    }
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let (exec, flow) = authorize_execution(&mut tx, &p, &id, Action::Execute, true).await?;
        let row: Option<(String, Option<Value>)> = sqlx::query_as(
            "SELECT id, input FROM flow_node_executions
              WHERE execution_id = $1 AND node_id = $2 AND node_type = 'human_task'
              ORDER BY attempt DESC, id DESC LIMIT 1 FOR UPDATE",
        )
        .bind(&id)
        .bind(&node_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((row_id, input)) = row else {
            return Err(AppError::NotFound);
        };
        let waiting: bool = sqlx::query_scalar(
            "SELECT status = 'WAITING_INPUT' FROM flow_node_executions WHERE id = $1",
        )
        .bind(&row_id)
        .fetch_one(&mut *tx)
        .await?;
        if exec.status != "WAITING_INPUT" || !waiting {
            return Err(AppError::Conflict(
                "la tarea no está esperando una respuesta".into(),
            ));
        }
        // Asignación: usuario concreto o rol mínimo (un ADMIN siempre puede).
        let input = input.unwrap_or(Value::Null);
        if !p.is_admin() {
            if let Some(uid) = input.get("assigneeUserId").and_then(Value::as_str)
                && uid != p.user_id
            {
                return Err(AppError::Forbidden);
            }
            if let Some(role) = input
                .get("assigneeRole")
                .and_then(Value::as_str)
                .and_then(Role::parse)
                && p.role < role
            {
                return Err(AppError::Forbidden);
            }
        }
        let node_output = json!({"output": output, "comment": comment, "completedBy": p.user_id});
        sqlx::query(
            "UPDATE flow_node_executions
                SET status = 'COMPLETED', output = $2, completed_by = $3, finished_at = now()
              WHERE id = $1",
        )
        .bind(&row_id)
        .bind(&node_output)
        .bind(&p.user_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE flow_executions
                SET status = 'RUNNING', run_after = now(), locked_by = NULL, locked_until = NULL,
                    context = jsonb_set(
                        jsonb_set(coalesce(context, '{}'::jsonb), '{nodes}', coalesce(context->'nodes', '{}'::jsonb), true),
                        ARRAY['nodes', $2::text], $3, true)
              WHERE id = $1",
        )
        .bind(&id)
        .bind(&node_id)
        .bind(&node_output)
        .execute(&mut *tx)
        .await?;
        store::notify(&mut tx, &id).await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "flow_execution",
                entity_id: &id,
                action: "human_task_completed",
                before: None,
                after: Some(json!({"flowId": flow.id, "nodeId": node_id})),
                reason: comment.as_deref(),
            },
        )
        .await?;
        let (exec, _) = authorize_execution(&mut tx, &p, &id, Action::Read, false).await?;
        Ok(Json(exec))
    }
    .await;
    finish_tx(tx, r).await
}
