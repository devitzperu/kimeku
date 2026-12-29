//! Actividades del día a día (todos): CRUD, transiciones con motivo, recurrencia, vista de
//! equipo y línea de tiempo.
//!
//! Pertenencia (`kimeku_authz::Resource::Todo`): el dueño lee y modifica; sus superiores en el
//! organigrama (y ADMIN) solo leen. `CLIENT` no usa estas rutas (tiene `/api/portal`).
//! Cada cambio deja `todo_events` (transiciones), `activity_log` y, si afecta al portal,
//! un `pg_notify` en la misma transacción.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use kimeku_authz::{Action, Kind, Principal, ProcessInfo, Resource, can};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};
use sqlx::PgConnection;
use sqlx::types::Json as SqlJson;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::auth::Auth;
use crate::domain::flows::store::finish_tx;
use crate::domain::portal;
use crate::domain::search::process_visible_internal_sql;
use crate::domain::todos::hierarchy;
use crate::domain::todos::recurrence::{self, RecurrenceError};
use crate::domain::todos::ts::{Ts, parse_rfc3339};
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

pub const TITLE_MAX: usize = 200;
pub const DESCRIPTION_MAX: usize = 10_000;
pub const REASON_MAX: usize = 1_000;
pub const TAGS_MAX: usize = 20;
const ID_MAX: usize = 64;
const TEAM_LIMIT: i64 = 1_000;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_todos, create_todo))
        .routes(routes!(quick_add))
        .routes(routes!(team_todos))
        .routes(routes!(todo_counts))
        .routes(routes!(start_historial_from_todo))
        .routes(routes!(get_todo, update_todo, patch_todo, delete_todo))
        .routes(routes!(list_events))
        .routes(routes!(transition))
}

// ───────────────────────── Tipos de la API ─────────────────────────

/// Estado de una actividad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TodoStatus {
    Pending,
    InProgress,
    Completed,
    Cancelled,
}

/// Prioridad de una actividad: `0` normal, `1` media, `2` alta.
pub struct TodoPriority;

impl utoipa::PartialSchema for TodoPriority {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        utoipa::openapi::schema::ObjectBuilder::new()
            .schema_type(utoipa::openapi::schema::Type::Integer)
            .format(Some(utoipa::openapi::SchemaFormat::KnownFormat(
                utoipa::openapi::KnownFormat::Int32,
            )))
            .enum_values(Some([0, 1, 2]))
            .description(Some("0 (normal), 1 (media), 2 (alta)"))
            .into()
    }
}

impl ToSchema for TodoPriority {}

/// Tipo de evento de la línea de tiempo de una actividad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TodoEventType {
    Created,
    Started,
    Paused,
    Completed,
    Reopened,
    Cancelled,
}

/// Conteo de mis actividades (o las de mi equipo) por estado.
#[derive(Debug, Default, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodoCounts {
    pub pending: i64,
    pub in_progress: i64,
    pub completed: i64,
    pub cancelled: i64,
    /// Pendientes o en curso con vencimiento pasado.
    pub overdue: i64,
    pub total: i64,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query, rename_all = "camelCase")]
pub struct CountsQuery {
    /// `true`: las de mis subordinados en el organigrama (sin incluir las mías).
    #[serde(default)]
    pub team: bool,
}

/// Cuerpo opcional de `start-historial`.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartHistorialInput {
    /// Notas iniciales del historial.
    #[serde(default)]
    pub notes: Option<String>,
}

/// Resultado de iniciar un historial desde una actividad.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct StartHistorialResult {
    pub todo: TodoView,
    /// Id del historial creado (`GET /api/historial/{id}`).
    pub historial_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct TagRef {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// Actividad tal como la ve un usuario interno.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TodoView {
    pub id: String,
    pub owner_id: String,
    pub owner_name: String,
    pub title: String,
    pub description: Option<String>,
    #[schema(value_type = TodoStatus)]
    pub status: String,
    #[schema(value_type = TodoPriority)]
    pub priority: i32,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub due_at: Option<Ts>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub alarm_at: Option<Ts>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub alarm_sent_at: Option<Ts>,
    /// Regla RFC 5545 (`FREQ=WEEKLY;BYDAY=MO`).
    pub rrule: Option<String>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub rrule_until: Option<Ts>,
    /// Raíz de la serie si es una ocurrencia de una actividad recurrente.
    pub parent_todo_id: Option<String>,
    /// Solo si quien consulta puede ver el proceso.
    pub process_id: Option<String>,
    pub process_title: Option<String>,
    pub visible_to_client: bool,
    pub client_id: Option<String>,
    pub client_name: Option<String>,
    #[schema(value_type = Vec<TagRef>)]
    pub tags: SqlJson<Vec<TagRef>>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub completed_at: Option<Ts>,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: Ts,
    #[schema(value_type = String, format = DateTime)]
    pub updated_at: Ts,
    /// Historial (ejecución del proceso) iniciado desde esta actividad, si quien consulta
    /// puede verlo.
    pub historial_id: Option<String>,
    #[schema(value_type = Option<crate::routes::historial::HistorialStatus>)]
    pub historial_status: Option<String>,
    /// Si quien consulta puede editarla o borrarla (solo el dueño).
    #[sqlx(skip)]
    pub can_edit: bool,
    /// Si puede cambiar su estado (`start`, `complete`, ...; solo el dueño).
    #[sqlx(skip)]
    pub can_transition: bool,
}

impl TodoView {
    /// Calcula las capacidades de `p` sobre la actividad con `can()`.
    fn with_flags(mut self, p: &Principal) -> Self {
        let res = Resource::Todo {
            org_id: p.org_id.clone(),
            owner_id: self.owner_id.clone(),
            visible_to_client: self.visible_to_client,
            client_id: self.client_id.clone(),
            owner_is_subordinate: false,
        };
        self.can_edit = can(p, Action::Update, &res).is_ok();
        self.can_transition = can(p, Action::Execute, &res).is_ok();
        self
    }
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodoPage {
    pub items: Vec<TodoView>,
    /// Cursor para la página siguiente (`?cursor=`), si hay más.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuickAddInput {
    pub title: String,
    #[serde(default)]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub due_at: Option<Ts>,
}

/// Creación o reemplazo completo (PUT).
#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TodoInput {
    pub title: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    #[schema(value_type = Option<TodoPriority>)]
    pub priority: Option<i32>,
    #[serde(default)]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub due_at: Option<Ts>,
    #[serde(default)]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub alarm_at: Option<Ts>,
    #[serde(default)]
    pub rrule: Option<String>,
    #[serde(default)]
    #[schema(value_type = Option<String>, format = DateTime)]
    pub rrule_until: Option<Ts>,
    #[serde(default)]
    pub process_id: Option<String>,
    #[serde(default)]
    pub tag_ids: Vec<String>,
    #[serde(default)]
    pub visible_to_client: bool,
    #[serde(default)]
    pub client_id: Option<String>,
}

fn double_option<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// Cambio parcial: un campo ausente no cambia; `null` lo borra.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TodoPatch {
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<String>, nullable)]
    pub description: Option<Option<String>>,
    #[serde(default)]
    #[schema(value_type = Option<TodoPriority>)]
    pub priority: Option<i32>,
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<String>, format = DateTime, nullable)]
    pub due_at: Option<Option<Ts>>,
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<String>, format = DateTime, nullable)]
    pub alarm_at: Option<Option<Ts>>,
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<String>, nullable)]
    pub rrule: Option<Option<String>>,
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<String>, format = DateTime, nullable)]
    pub rrule_until: Option<Option<Ts>>,
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<String>, nullable)]
    pub process_id: Option<Option<String>>,
    #[serde(default)]
    pub tag_ids: Option<Vec<String>>,
    #[serde(default)]
    pub visible_to_client: Option<bool>,
    #[serde(default, deserialize_with = "double_option")]
    #[schema(value_type = Option<String>, nullable)]
    pub client_id: Option<Option<String>>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransitionInput {
    /// Motivo opcional (máx. 1000 caracteres); queda en la línea de tiempo.
    #[serde(default)]
    pub reason: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TransitionResult {
    pub todo: TodoView,
    /// Siguiente ocurrencia creada al completar una actividad recurrente.
    pub next_occurrence: Option<TodoView>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ActorRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TodoEventView {
    pub id: String,
    #[serde(rename = "type")]
    #[schema(value_type = TodoEventType)]
    pub kind: String,
    pub actor: Option<ActorRef>,
    pub reason: Option<String>,
    #[schema(value_type = String, format = DateTime)]
    pub created_at: Ts,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TeamGroup {
    pub user_id: String,
    pub user_name: String,
    pub todos: Vec<TodoView>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query, rename_all = "camelCase")]
pub struct ListQuery {
    #[param(value_type = Option<TodoStatus>)]
    pub status: Option<String>,
    /// Vencimiento desde (RFC 3339, inclusive).
    pub due_from: Option<String>,
    /// Vencimiento hasta (RFC 3339, inclusive).
    pub due_to: Option<String>,
    pub tag_id: Option<String>,
    pub process_id: Option<String>,
    /// Por defecto 50, máximo 200.
    pub limit: Option<i64>,
    pub cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query, rename_all = "camelCase")]
pub struct TeamQuery {
    /// Usuario raíz del equipo (por defecto, quien consulta).
    pub root_user_id: Option<String>,
    #[param(value_type = Option<TodoStatus>)]
    pub status: Option<String>,
    pub due_from: Option<String>,
    pub due_to: Option<String>,
}

// ───────────────────────── Filas y utilidades ─────────────────────────

/// (org_id, created_by, area_ids, client_ids) de un proceso.
#[derive(sqlx::FromRow)]
struct ProcessRow(String, Option<String>, Vec<String>, Vec<String>);

/// (id, type, actor_id, actor_name, reason, created_at) de un evento.
#[derive(sqlx::FromRow)]
struct EventRow(
    String,
    String,
    Option<String>,
    Option<String>,
    Option<String>,
    Ts,
);

#[derive(Debug, Clone, sqlx::FromRow)]
struct TodoRow {
    id: String,
    org_id: String,
    owner_id: String,
    title: String,
    description: Option<String>,
    status: String,
    priority: i32,
    due_at: Option<Ts>,
    alarm_at: Option<Ts>,
    rrule: Option<String>,
    rrule_until: Option<Ts>,
    parent_todo_id: Option<String>,
    process_id: Option<String>,
    visible_to_client: bool,
    client_id: Option<String>,
    created_at: Ts,
    historial_id: Option<String>,
}

const ROW_COLUMNS: &str = "id, org_id, owner_id, title, description, status, priority, due_at, alarm_at, \
     rrule, rrule_until, parent_todo_id, process_id, visible_to_client, client_id, created_at, historial_id";

impl TodoRow {
    fn portal_client(&self) -> Option<&str> {
        if self.visible_to_client {
            self.client_id.as_deref()
        } else {
            None
        }
    }
    fn snapshot(&self) -> Value {
        json!({
            "title": self.title,
            "description": self.description,
            "status": self.status,
            "priority": self.priority,
            "dueAt": self.due_at,
            "alarmAt": self.alarm_at,
            "rrule": self.rrule,
            "rruleUntil": self.rrule_until,
            "parentTodoId": self.parent_todo_id,
            "processId": self.process_id,
            "visibleToClient": self.visible_to_client,
            "clientId": self.client_id,
            "historialId": self.historial_id,
        })
    }
}

/// SELECT de la vista interna. Parámetros fijos: `$1` org, `$2` usuario que consulta,
/// `$3` es ADMIN, `$4` áreas del usuario (para decidir si ve el proceso vinculado).
fn view_select() -> String {
    let vis = process_visible_internal_sql("p", 2, 3, 4);
    let hvis = process_visible_internal_sql("hp", 2, 3, 4);
    format!(
        "SELECT t.id, t.owner_id, u.name AS owner_name, t.title, t.description, t.status, t.priority,
                t.due_at, t.alarm_at, t.alarm_sent_at, t.rrule, t.rrule_until, t.parent_todo_id,
                CASE WHEN p.id IS NOT NULL AND {vis} THEN p.id END AS process_id,
                CASE WHEN p.id IS NOT NULL AND {vis} THEN p.title END AS process_title,
                t.visible_to_client, t.client_id, c.name AS client_name,
                COALESCE((
                    SELECT json_agg(json_build_object('id', tg.id, 'name', tg.name, 'color', tg.color) ORDER BY tg.name)
                    FROM todo_tags tt JOIN tags tg ON tg.id = tt.tag_id WHERE tt.todo_id = t.id
                ), '[]'::json) AS tags,
                t.completed_at, t.created_at, t.updated_at,
                CASE WHEN hp.id IS NOT NULL AND (h.owner_id IS NOT DISTINCT FROM $2 OR {hvis}) THEN h.id END AS historial_id,
                CASE WHEN hp.id IS NOT NULL AND (h.owner_id IS NOT DISTINCT FROM $2 OR {hvis}) THEN h.status END AS historial_status
         FROM todos t
         JOIN users u ON u.id = t.owner_id
         LEFT JOIN clients c ON c.id = t.client_id AND c.org_id = t.org_id
         LEFT JOIN processes p ON p.id = t.process_id AND p.org_id = t.org_id
         LEFT JOIN historiales h ON h.id = t.historial_id AND h.org_id = t.org_id
         LEFT JOIN processes hp ON hp.id = h.process_id AND hp.org_id = t.org_id
         WHERE t.org_id = $1"
    )
}

fn require_internal(p: &Principal) -> AppResult<()> {
    if p.role.is_internal() {
        Ok(())
    } else {
        Err(AppError::Forbidden)
    }
}

fn check_id(id: &str) -> AppResult<()> {
    if id.is_empty() || id.len() > ID_MAX {
        Err(AppError::NotFound)
    } else {
        Ok(())
    }
}

fn parse_status(s: Option<&str>) -> AppResult<Option<String>> {
    match s {
        None | Some("") => Ok(None),
        Some(v @ ("PENDING" | "IN_PROGRESS" | "COMPLETED" | "CANCELLED")) => Ok(Some(v.into())),
        Some(_) => Err(AppError::bad_request("estado no válido")),
    }
}

fn parse_date_param(s: Option<&str>, name: &str) -> AppResult<Option<Ts>> {
    match s {
        None | Some("") => Ok(None),
        Some(v) => parse_rfc3339(v)
            .map(Some)
            .ok_or_else(|| AppError::bad_request(format!("{name}: fecha RFC 3339 no válida"))),
    }
}

async fn fetch_view(conn: &mut PgConnection, p: &Principal, id: &str) -> AppResult<TodoView> {
    let sql = format!("{} AND t.id = $5", view_select());
    let v: TodoView = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&p.org_id)
        .bind(&p.user_id)
        .bind(p.is_admin())
        .bind(&p.area_ids)
        .bind(id)
        .fetch_one(conn)
        .await?;
    Ok(v.with_flags(p))
}

async fn load_row(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
    for_update: bool,
) -> sqlx::Result<Option<TodoRow>> {
    let lock = if for_update { " FOR UPDATE" } else { "" };
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {ROW_COLUMNS} FROM todos WHERE id = $1 AND org_id = $2{lock}"
    )))
    .bind(id)
    .bind(org_id)
    .fetch_optional(conn)
    .await
}

/// Carga la actividad y decide con `can`. No visible → 404; visible sin permiso → 403.
///
/// Con `for_update`, primero se autoriza **sin bloquear** (quien no tiene permiso no llega a
/// tomar el bloqueo de la fila) y luego se bloquea y se vuelve a comprobar.
async fn authorize(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
    action: Action,
    for_update: bool,
) -> AppResult<TodoRow> {
    if for_update {
        authorize_once(conn, p, id, action, false).await?;
    }
    authorize_once(conn, p, id, action, for_update).await
}

async fn authorize_once(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
    action: Action,
    for_update: bool,
) -> AppResult<TodoRow> {
    check_id(id)?;
    let row = load_row(conn, &p.org_id, id, for_update)
        .await?
        .ok_or(AppError::NotFound)?;
    let sub = row.owner_id != p.user_id
        && p.role.is_internal()
        && hierarchy::is_ancestor(conn, &p.org_id, &p.user_id, &row.owner_id).await?;
    let res = Resource::Todo {
        org_id: row.org_id.clone(),
        owner_id: row.owner_id.clone(),
        visible_to_client: row.visible_to_client,
        client_id: row.client_id.clone(),
        owner_is_subordinate: sub,
    };
    if can(p, Action::Read, &res).is_err() {
        return Err(AppError::NotFound);
    }
    can(p, action, &res)?;
    Ok(row)
}

async fn insert_event(
    conn: &mut PgConnection,
    todo_id: &str,
    kind: &str,
    actor: &Principal,
    reason: Option<&str>,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO todo_events (todo_id, type, actor_id, reason) VALUES ($1, $2, $3, $4)",
    )
    .bind(todo_id)
    .bind(kind)
    .bind(&actor.user_id)
    .bind(reason)
    .execute(conn)
    .await?;
    Ok(())
}

/// Campos editables, ya normalizados y validados.
#[derive(Debug, Clone, PartialEq)]
struct Fields {
    title: String,
    description: Option<String>,
    priority: i32,
    due_at: Option<Ts>,
    alarm_at: Option<Ts>,
    rrule: Option<String>,
    rrule_until: Option<Ts>,
    process_id: Option<String>,
    visible_to_client: bool,
    client_id: Option<String>,
}

fn norm_title(t: &str) -> AppResult<String> {
    let t = t.trim();
    if t.is_empty() {
        return Err(AppError::bad_request("el título es obligatorio"));
    }
    if t.chars().count() > TITLE_MAX {
        return Err(AppError::bad_request(format!(
            "el título admite como máximo {TITLE_MAX} caracteres"
        )));
    }
    Ok(t.to_string())
}

fn norm_description(d: Option<String>) -> AppResult<Option<String>> {
    match d {
        Some(d) if d.trim().is_empty() => Ok(None),
        Some(d) if d.chars().count() > DESCRIPTION_MAX => Err(AppError::bad_request(format!(
            "la descripción admite como máximo {DESCRIPTION_MAX} caracteres"
        ))),
        other => Ok(other),
    }
}

fn norm_opt_id(v: Option<String>) -> AppResult<Option<String>> {
    match v {
        Some(s) if s.trim().is_empty() => Ok(None),
        Some(s) if s.len() > ID_MAX => Err(AppError::bad_request("identificador no válido")),
        other => Ok(other),
    }
}

fn norm_rrule(r: Option<String>) -> AppResult<Option<String>> {
    let Some(r) = r else { return Ok(None) };
    let r = r.trim();
    if r.is_empty() {
        return Ok(None);
    }
    recurrence::validate(r).map_err(|e| match e {
        RecurrenceError::TooLong => AppError::bad_request(format!(
            "la regla de recurrencia admite como máximo {} caracteres",
            recurrence::MAX_RRULE_LEN
        )),
        other => AppError::bad_request(other.to_string()),
    })?;
    Ok(Some(r.to_string()))
}

/// Fechas admitidas: 1970-01-01 ..= 2100-12-31 (UTC).
fn check_date_range(name: &str, v: Option<Ts>) -> AppResult<()> {
    if v.is_some_and(|t| !recurrence::in_range(t.0)) {
        return Err(AppError::bad_request(format!(
            "{name}: fecha fuera del rango admitido (1970-01-01 a 2100-12-31)"
        )));
    }
    Ok(())
}

impl Fields {
    fn finalize(mut self) -> AppResult<Self> {
        if !(0..=2).contains(&self.priority) {
            return Err(AppError::bad_request("la prioridad debe estar entre 0 y 2"));
        }
        if self.visible_to_client {
            if self.client_id.is_none() {
                return Err(AppError::bad_request(
                    "selecciona un cliente para mostrar esta actividad",
                ));
            }
        } else {
            self.client_id = None;
        }
        if self.rrule.is_none() {
            self.rrule_until = None;
        }
        for (name, v) in [
            ("dueAt", self.due_at),
            ("alarmAt", self.alarm_at),
            ("rruleUntil", self.rrule_until),
        ] {
            check_date_range(name, v)?;
        }
        Ok(self)
    }

    fn from_input(i: TodoInput) -> AppResult<(Self, Vec<String>)> {
        let f = Fields {
            title: norm_title(&i.title)?,
            description: norm_description(i.description)?,
            priority: i.priority.unwrap_or(0),
            due_at: i.due_at,
            alarm_at: i.alarm_at,
            rrule: norm_rrule(i.rrule)?,
            rrule_until: i.rrule_until,
            process_id: norm_opt_id(i.process_id)?,
            visible_to_client: i.visible_to_client,
            client_id: norm_opt_id(i.client_id)?,
        }
        .finalize()?;
        Ok((f, i.tag_ids))
    }

    fn from_row(r: &TodoRow) -> Self {
        Fields {
            title: r.title.clone(),
            description: r.description.clone(),
            priority: r.priority,
            due_at: r.due_at,
            alarm_at: r.alarm_at,
            rrule: r.rrule.clone(),
            rrule_until: r.rrule_until,
            process_id: r.process_id.clone(),
            visible_to_client: r.visible_to_client,
            client_id: r.client_id.clone(),
        }
    }

    fn apply_patch(mut self, patch: TodoPatch) -> AppResult<(Self, Option<Vec<String>>)> {
        if let Some(t) = patch.title {
            self.title = norm_title(&t)?;
        }
        if let Some(d) = patch.description {
            self.description = norm_description(d)?;
        }
        if let Some(pr) = patch.priority {
            self.priority = pr;
        }
        if let Some(d) = patch.due_at {
            self.due_at = d;
        }
        if let Some(a) = patch.alarm_at {
            self.alarm_at = a;
        }
        if let Some(r) = patch.rrule {
            self.rrule = norm_rrule(r)?;
        }
        if let Some(u) = patch.rrule_until {
            self.rrule_until = u;
        }
        if let Some(pid) = patch.process_id {
            self.process_id = norm_opt_id(pid)?;
        }
        if let Some(v) = patch.visible_to_client {
            self.visible_to_client = v;
        }
        if let Some(c) = patch.client_id {
            self.client_id = norm_opt_id(c)?;
        }
        Ok((self.finalize()?, patch.tag_ids))
    }

    fn alarm_changed(&self, other: &Fields) -> bool {
        self.alarm_at != other.alarm_at
            || self.rrule != other.rrule
            || self.rrule_until != other.rrule_until
            || self.due_at != other.due_at
    }
}

/// Valida referencias contra la BD: proceso visible, cliente y etiquetas de la organización.
/// `prev` = campos anteriores (no se revalida lo que no cambió).
async fn validate_refs(
    conn: &mut PgConnection,
    p: &Principal,
    f: &Fields,
    prev: Option<&Fields>,
    tag_ids: Option<&[String]>,
) -> AppResult<Option<Vec<String>>> {
    if let Some(pid) = &f.process_id
        && prev.and_then(|x| x.process_id.as_ref()) != Some(pid)
    {
        let info: Option<ProcessRow> = sqlx::query_as(
            "SELECT p.org_id, p.created_by,
                    ARRAY(SELECT area_id FROM process_areas WHERE process_id = p.id),
                    ARRAY(SELECT client_id FROM process_clients WHERE process_id = p.id)
             FROM processes p WHERE p.id = $1 AND p.org_id = $2",
        )
        .bind(pid)
        .bind(&p.org_id)
        .fetch_optional(&mut *conn)
        .await?;
        let visible = info.is_some_and(|ProcessRow(org_id, created_by, area_ids, client_ids)| {
            can(
                p,
                Action::Read,
                &Resource::Process(ProcessInfo {
                    org_id,
                    created_by,
                    area_ids,
                    client_ids,
                }),
            )
            .is_ok()
        });
        if !visible {
            return Err(AppError::bad_request("proceso no válido"));
        }
    }
    if let Some(cid) = &f.client_id
        && prev.and_then(|x| x.client_id.as_ref()) != Some(cid)
    {
        let ok: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM clients WHERE id = $1 AND org_id = $2)",
        )
        .bind(cid)
        .bind(&p.org_id)
        .fetch_one(&mut *conn)
        .await?;
        if !ok {
            return Err(AppError::bad_request("cliente no válido"));
        }
    }
    let Some(tags) = tag_ids else {
        return Ok(None);
    };
    let mut tags: Vec<String> = tags.to_vec();
    tags.sort();
    tags.dedup();
    if tags.len() > TAGS_MAX {
        return Err(AppError::bad_request(format!(
            "como máximo {TAGS_MAX} etiquetas"
        )));
    }
    if tags.iter().any(|t| t.is_empty() || t.len() > ID_MAX) {
        return Err(AppError::bad_request("etiqueta no válida"));
    }
    if !tags.is_empty() {
        let n: i64 =
            sqlx::query_scalar("SELECT count(*) FROM tags WHERE org_id = $1 AND id = ANY($2)")
                .bind(&p.org_id)
                .bind(&tags)
                .fetch_one(&mut *conn)
                .await?;
        if n != tags.len() as i64 {
            return Err(AppError::bad_request("etiqueta no válida"));
        }
    }
    Ok(Some(tags))
}

async fn replace_tags(conn: &mut PgConnection, todo_id: &str, tags: &[String]) -> sqlx::Result<()> {
    sqlx::query("DELETE FROM todo_tags WHERE todo_id = $1")
        .bind(todo_id)
        .execute(&mut *conn)
        .await?;
    if !tags.is_empty() {
        sqlx::query("INSERT INTO todo_tags (todo_id, tag_id) SELECT $1, unnest($2::text[])")
            .bind(todo_id)
            .bind(tags)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

async fn insert_todo(
    conn: &mut PgConnection,
    p: &Principal,
    f: &Fields,
    status: &str,
    parent: Option<&str>,
) -> sqlx::Result<String> {
    sqlx::query_scalar(
        "INSERT INTO todos (org_id, owner_id, title, description, status, priority, due_at, alarm_at,
                            rrule, rrule_until, parent_todo_id, process_id, visible_to_client, client_id)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14) RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&p.user_id)
    .bind(&f.title)
    .bind(&f.description)
    .bind(status)
    .bind(f.priority)
    .bind(f.due_at)
    .bind(f.alarm_at)
    .bind(&f.rrule)
    .bind(f.rrule_until)
    .bind(parent)
    .bind(&f.process_id)
    .bind(f.visible_to_client)
    .bind(&f.client_id)
    .fetch_one(conn)
    .await
}

/// Crea una actividad nueva (con evento CREATED, trazabilidad y aviso al portal).
async fn create_inner(
    state: &AppState,
    p: &Principal,
    f: Fields,
    tag_ids: Vec<String>,
) -> AppResult<TodoView> {
    let mut tx = state.pool.begin().await?;
    let tags = validate_refs(&mut tx, p, &f, None, Some(&tag_ids))
        .await?
        .unwrap_or_default();
    let id = insert_todo(&mut tx, p, &f, "PENDING", None).await?;
    replace_tags(&mut tx, &id, &tags).await?;
    insert_event(&mut tx, &id, "CREATED", p, None).await?;
    let row = load_row(&mut tx, &p.org_id, &id, false)
        .await?
        .ok_or(AppError::NotFound)?;
    activity::record(
        &mut tx,
        p,
        Entry {
            entity_type: "todo",
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(row.snapshot()),
            reason: None,
        },
    )
    .await?;
    portal::notify_visibility_change(&mut tx, &p.org_id, &id, None, row.portal_client()).await?;
    let view = fetch_view(&mut tx, p, &id).await?;
    tx.commit().await?;
    Ok(view)
}

#[derive(Serialize, Deserialize)]
struct Cursor {
    d: Option<Ts>,
    i: String,
}

fn encode_cursor(v: &TodoView) -> String {
    let c = Cursor {
        d: v.due_at,
        i: v.id.clone(),
    };
    URL_SAFE_NO_PAD.encode(serde_json::to_vec(&c).unwrap_or_default())
}

fn decode_cursor(s: &str) -> AppResult<Cursor> {
    if s.len() > 400 {
        return Err(AppError::bad_request("cursor no válido"));
    }
    URL_SAFE_NO_PAD
        .decode(s)
        .ok()
        .and_then(|b| serde_json::from_slice::<Cursor>(&b).ok())
        .filter(|c| c.i.len() <= ID_MAX)
        .ok_or_else(|| AppError::bad_request("cursor no válido"))
}

// ───────────────────────── Handlers ─────────────────────────

/// Mis actividades (filtros por estado, vencimiento, etiqueta y proceso; paginadas).
#[utoipa::path(get, path = "/todos", tag = "todos", params(ListQuery),
    responses((status = 200, body = TodoPage), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn list_todos(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<TodoPage>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Todo,
        },
    )?;
    require_internal(&p)?;
    let status = parse_status(q.status.as_deref())?;
    let from = parse_date_param(q.due_from.as_deref(), "dueFrom")?;
    let to = parse_date_param(q.due_to.as_deref(), "dueTo")?;
    let tag_id = norm_opt_id(q.tag_id)?;
    let process_id = norm_opt_id(q.process_id)?;
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let cursor = q.cursor.as_deref().map(decode_cursor).transpose()?;
    let (has_cursor, c_due, c_id) = match cursor {
        Some(c) => (true, c.d, c.i),
        None => (false, None, String::new()),
    };
    let sql = format!(
        "{} AND t.owner_id = $2
           AND ($5::text IS NULL OR t.status = $5)
           AND ($6::timestamptz IS NULL OR t.due_at >= $6)
           AND ($7::timestamptz IS NULL OR t.due_at <= $7)
           AND ($8::text IS NULL OR EXISTS (SELECT 1 FROM todo_tags x WHERE x.todo_id = t.id AND x.tag_id = $8))
           AND ($9::text IS NULL OR t.process_id = $9)
           AND (NOT $10
                OR ($11::timestamptz IS NOT NULL AND (t.due_at > $11 OR (t.due_at = $11 AND t.id > $12) OR t.due_at IS NULL))
                OR ($11::timestamptz IS NULL AND t.due_at IS NULL AND t.id > $12))
         ORDER BY t.due_at ASC NULLS LAST, t.id ASC
         LIMIT $13",
        view_select()
    );
    let mut items: Vec<TodoView> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&p.org_id)
        .bind(&p.user_id)
        .bind(p.is_admin())
        .bind(&p.area_ids)
        .bind(status)
        .bind(from)
        .bind(to)
        .bind(tag_id)
        .bind(process_id)
        .bind(has_cursor)
        .bind(c_due)
        .bind(c_id)
        .bind(limit + 1)
        .fetch_all(&state.pool)
        .await?;
    let next_cursor = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(encode_cursor)
    } else {
        None
    };
    let items = items.into_iter().map(|v| v.with_flags(&p)).collect();
    Ok(Json(TodoPage { items, next_cursor }))
}

/// Crea una actividad completa.
#[utoipa::path(post, path = "/todos", tag = "todos", request_body = TodoInput,
    responses((status = 201, body = TodoView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn create_todo(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(input): Json<TodoInput>,
) -> AppResult<(StatusCode, Json<TodoView>)> {
    can(
        &p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Todo,
        },
    )?;
    require_internal(&p)?;
    let (f, tags) = Fields::from_input(input)?;
    let view = create_inner(&state, &p, f, tags).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Alta rápida: solo título (y vencimiento opcional).
#[utoipa::path(post, path = "/todos/quick", tag = "todos", request_body = QuickAddInput,
    responses((status = 201, body = TodoView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn quick_add(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(input): Json<QuickAddInput>,
) -> AppResult<(StatusCode, Json<TodoView>)> {
    can(
        &p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Todo,
        },
    )?;
    require_internal(&p)?;
    check_date_range("dueAt", input.due_at)?;
    let f = Fields {
        title: norm_title(&input.title)?,
        description: None,
        priority: 0,
        due_at: input.due_at,
        alarm_at: None,
        rrule: None,
        rrule_until: None,
        process_id: None,
        visible_to_client: false,
        client_id: None,
    };
    let view = create_inner(&state, &p, f, Vec::new()).await?;
    Ok((StatusCode::CREATED, Json(view)))
}

/// Actividades del equipo: subordinados de `rootUserId` en el organigrama, agrupadas por persona.
/// Solo si quien consulta es la raíz, un superior suyo o ADMIN.
#[utoipa::path(get, path = "/todos/team", tag = "todos", params(TeamQuery),
    responses((status = 200, body = Vec<TeamGroup>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn team_todos(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<TeamQuery>,
) -> AppResult<Json<Vec<TeamGroup>>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Todo,
        },
    )?;
    require_internal(&p)?;
    let status = parse_status(q.status.as_deref())?;
    let from = parse_date_param(q.due_from.as_deref(), "dueFrom")?;
    let to = parse_date_param(q.due_to.as_deref(), "dueTo")?;
    let root = norm_opt_id(q.root_user_id)?.unwrap_or_else(|| p.user_id.clone());
    let mut conn = state.pool.acquire().await?;
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND org_id = $2)")
            .bind(&root)
            .bind(&p.org_id)
            .fetch_one(&mut *conn)
            .await?;
    if !exists {
        return Err(AppError::NotFound);
    }
    let in_line = root == p.user_id
        || hierarchy::is_ancestor(&mut conn, &p.org_id, &p.user_id, &root).await?;
    if !in_line && !p.is_admin() {
        return Err(AppError::Forbidden);
    }
    let subs = hierarchy::subordinate_user_ids(&mut conn, &p.org_id, &root).await?;
    if subs.is_empty() {
        return Ok(Json(Vec::new()));
    }
    let sql = format!(
        "{} AND t.owner_id = ANY($5)
           AND ($6::text IS NULL OR t.status = $6)
           AND ($7::timestamptz IS NULL OR t.due_at >= $7)
           AND ($8::timestamptz IS NULL OR t.due_at <= $8)
         ORDER BY u.name, t.owner_id, t.due_at ASC NULLS LAST, t.id
         LIMIT {TEAM_LIMIT}",
        view_select()
    );
    let rows: Vec<TodoView> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&p.org_id)
        .bind(&p.user_id)
        .bind(p.is_admin())
        .bind(&p.area_ids)
        .bind(&subs)
        .bind(status)
        .bind(from)
        .bind(to)
        .fetch_all(&mut *conn)
        .await?;
    let mut groups: Vec<TeamGroup> = Vec::new();
    for t in rows {
        // Defensa en profundidad: cada fila pasa por `can`.
        let res = Resource::Todo {
            org_id: p.org_id.clone(),
            owner_id: t.owner_id.clone(),
            visible_to_client: t.visible_to_client,
            client_id: t.client_id.clone(),
            owner_is_subordinate: in_line,
        };
        if can(&p, Action::Read, &res).is_err() {
            continue;
        }
        let t = t.with_flags(&p);
        match groups.last_mut() {
            Some(g) if g.user_id == t.owner_id => g.todos.push(t),
            _ => groups.push(TeamGroup {
                user_id: t.owner_id.clone(),
                user_name: t.owner_name.clone(),
                todos: vec![t],
            }),
        }
    }
    Ok(Json(groups))
}

/// Conteo por estado de mis actividades, o con `?team=true` de las de mis subordinados en el
/// organigrama (para el panel de inicio).
#[utoipa::path(get, path = "/todos/counts", tag = "todos", params(CountsQuery),
    responses((status = 200, body = TodoCounts), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn todo_counts(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<CountsQuery>,
) -> AppResult<Json<TodoCounts>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Todo,
        },
    )?;
    require_internal(&p)?;
    let mut conn = state.pool.acquire().await?;
    let owners = if q.team {
        hierarchy::subordinate_user_ids(&mut conn, &p.org_id, &p.user_id).await?
    } else {
        vec![p.user_id.clone()]
    };
    // Defensa en profundidad: cada dueño contado debe ser legible con `can()`.
    let owners: Vec<String> = owners
        .into_iter()
        .filter(|o| {
            can(
                &p,
                Action::Read,
                &Resource::Todo {
                    org_id: p.org_id.clone(),
                    owner_id: o.clone(),
                    visible_to_client: false,
                    client_id: None,
                    owner_is_subordinate: *o != p.user_id,
                },
            )
            .is_ok()
        })
        .collect();
    if owners.is_empty() {
        return Ok(Json(TodoCounts::default()));
    }
    let (pending, in_progress, completed, cancelled, overdue, total): (
        i64,
        i64,
        i64,
        i64,
        i64,
        i64,
    ) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE status = 'PENDING'),
                    count(*) FILTER (WHERE status = 'IN_PROGRESS'),
                    count(*) FILTER (WHERE status = 'COMPLETED'),
                    count(*) FILTER (WHERE status = 'CANCELLED'),
                    count(*) FILTER (WHERE status IN ('PENDING', 'IN_PROGRESS') AND due_at < now()),
                    count(*)
             FROM todos WHERE org_id = $1 AND owner_id = ANY($2)",
    )
    .bind(&p.org_id)
    .bind(&owners)
    .fetch_one(&mut *conn)
    .await?;
    Ok(Json(TodoCounts {
        pending,
        in_progress,
        completed,
        cancelled,
        overdue,
        total,
    }))
}

/// Inicia un historial (ejecución paso a paso) del proceso vinculado a la actividad, con su
/// título, y lo vincula. Solo el dueño; la actividad debe tener un proceso visible y estar
/// `PENDING` (pasa a `IN_PROGRESS` con un evento `STARTED`) o `IN_PROGRESS`. Queda en la
/// trazabilidad de la actividad (`historial_started`) y del historial (`created`).
#[utoipa::path(post, path = "/todos/{id}/start-historial", tag = "todos", params(("id" = String, Path)),
    request_body(content = Option<StartHistorialInput>, description = "Opcional"),
    responses(
        (status = 201, body = StartHistorialResult),
        (status = 400, body = ErrorBody, description = "Sin proceso o proceso no visible"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "Ya tiene historial o está terminada")
    ),
    security(("session" = []), ("api_key" = [])))]
async fn start_historial_from_todo(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    body: Option<Json<StartHistorialInput>>,
) -> AppResult<(StatusCode, Json<StartHistorialResult>)> {
    require_internal(&p)?;
    let notes = body.and_then(|Json(b)| b.notes);
    let notes = crate::routes::bitacora::validate_text(
        notes.as_deref(),
        crate::routes::historial::MAX_NOTES,
        "las notas",
    )?;
    let mut tx = state.pool.begin().await?;
    let r = start_historial_in_tx(&mut tx, &p, &id, notes.as_deref()).await;
    Ok((StatusCode::CREATED, Json(finish_tx(tx, r).await?)))
}

async fn start_historial_in_tx(
    tx: &mut PgConnection,
    p: &Principal,
    id: &str,
    notes: Option<&str>,
) -> AppResult<StartHistorialResult> {
    // Autoriza sin bloquear y luego bloquea la fila y vuelve a comprobar.
    let row = authorize(tx, p, id, Action::Execute, true).await?;
    if row.historial_id.is_some() {
        return Err(AppError::Conflict(
            "la actividad ya tiene un historial".into(),
        ));
    }
    if !matches!(row.status.as_str(), "PENDING" | "IN_PROGRESS") {
        return Err(AppError::Conflict(format!(
            "no se puede iniciar un historial de una actividad en estado {}",
            row.status
        )));
    }
    let Some(process_id) = row.process_id.clone() else {
        return Err(AppError::bad_request(
            "la actividad no está vinculada a un proceso",
        ));
    };
    let hid =
        crate::routes::historial::create_in_tx(tx, p, &process_id, &row.title, notes, Some(id))
            .await
            .map_err(|e| match e {
                AppError::BadRequest(_) => AppError::bad_request("proceso no válido"),
                other => other,
            })?;
    sqlx::query(
        "UPDATE todos SET historial_id = $3, status = 'IN_PROGRESS' WHERE id = $1 AND org_id = $2",
    )
    .bind(id)
    .bind(&p.org_id)
    .bind(&hid)
    .execute(&mut *tx)
    .await?;
    if row.status == "PENDING" {
        insert_event(tx, id, "STARTED", p, Some("historial iniciado")).await?;
    }
    activity::record(
        tx,
        p,
        Entry {
            entity_type: "todo",
            entity_id: id,
            action: "historial_started",
            before: Some(json!({ "status": row.status, "historialId": null })),
            after: Some(json!({ "status": "IN_PROGRESS", "historialId": hid })),
            reason: None,
        },
    )
    .await?;
    if let Some(client) = row.portal_client() {
        portal::notify(tx, &p.org_id, client, portal::PortalEventKind::Upsert, id).await?;
    }
    Ok(StartHistorialResult {
        todo: fetch_view(tx, p, id).await?,
        historial_id: hid,
    })
}

/// Detalle de una actividad (dueño, superiores o ADMIN).
#[utoipa::path(get, path = "/todos/{id}", tag = "todos", params(("id" = String, Path)),
    responses((status = 200, body = TodoView), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn get_todo(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<TodoView>> {
    require_internal(&p)?;
    let mut conn = state.pool.acquire().await?;
    authorize(&mut conn, &p, &id, Action::Read, false).await?;
    Ok(Json(fetch_view(&mut conn, &p, &id).await?))
}

/// Guarda campos (común a PUT y PATCH).
async fn save(
    state: &AppState,
    p: &Principal,
    id: &str,
    change: impl FnOnce(Fields) -> AppResult<(Fields, Option<Vec<String>>)>,
) -> AppResult<TodoView> {
    let mut tx = state.pool.begin().await?;
    let r = save_in_tx(&mut tx, p, id, change).await;
    finish_tx(tx, r).await
}

async fn save_in_tx(
    tx: &mut PgConnection,
    p: &Principal,
    id: &str,
    change: impl FnOnce(Fields) -> AppResult<(Fields, Option<Vec<String>>)>,
) -> AppResult<TodoView> {
    let row = authorize(tx, p, id, Action::Update, true).await?;
    let prev = Fields::from_row(&row);
    let (f, tag_ids) = change(prev.clone())?;
    let tags = validate_refs(tx, p, &f, Some(&prev), tag_ids.as_deref()).await?;
    let reset_alarm = f.alarm_changed(&prev);
    sqlx::query(
        "UPDATE todos SET title = $3, description = $4, priority = $5, due_at = $6, alarm_at = $7,
                rrule = $8, rrule_until = $9, process_id = $10, visible_to_client = $11, client_id = $12,
                alarm_sent_at = CASE WHEN $13 THEN NULL ELSE alarm_sent_at END
         WHERE id = $1 AND org_id = $2",
    )
    .bind(id)
    .bind(&p.org_id)
    .bind(&f.title)
    .bind(&f.description)
    .bind(f.priority)
    .bind(f.due_at)
    .bind(f.alarm_at)
    .bind(&f.rrule)
    .bind(f.rrule_until)
    .bind(&f.process_id)
    .bind(f.visible_to_client)
    .bind(&f.client_id)
    .bind(reset_alarm)
    .execute(&mut *tx)
    .await?;
    if let Some(tags) = &tags {
        replace_tags(tx, id, tags).await?;
    }
    let after = load_row(tx, &p.org_id, id, false)
        .await?
        .ok_or(AppError::NotFound)?;
    let mut after_snap = after.snapshot();
    if let Some(tags) = &tags {
        after_snap["tagIds"] = json!(tags);
    }
    activity::record(
        tx,
        p,
        Entry {
            entity_type: "todo",
            entity_id: id,
            action: "updated",
            before: Some(row.snapshot()),
            after: Some(after_snap),
            reason: None,
        },
    )
    .await?;
    portal::notify_visibility_change(
        tx,
        &p.org_id,
        id,
        row.portal_client(),
        after.portal_client(),
    )
    .await?;
    fetch_view(tx, p, id).await
}

/// Reemplaza todos los campos de una actividad (solo el dueño).
#[utoipa::path(put, path = "/todos/{id}", tag = "todos", params(("id" = String, Path)), request_body = TodoInput,
    responses((status = 200, body = TodoView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn update_todo(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Json(input): Json<TodoInput>,
) -> AppResult<Json<TodoView>> {
    require_internal(&p)?;
    let view = save(&state, &p, &id, |_| {
        let (f, tags) = Fields::from_input(input)?;
        Ok((f, Some(tags)))
    })
    .await?;
    Ok(Json(view))
}

/// Cambia solo los campos enviados (solo el dueño).
#[utoipa::path(patch, path = "/todos/{id}", tag = "todos", params(("id" = String, Path)), request_body = TodoPatch,
    responses((status = 200, body = TodoView), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn patch_todo(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Json(patch): Json<TodoPatch>,
) -> AppResult<Json<TodoView>> {
    require_internal(&p)?;
    let view = save(&state, &p, &id, |prev| prev.apply_patch(patch)).await?;
    Ok(Json(view))
}

/// Elimina una actividad (solo el dueño). Si era la raíz de una serie, la siguiente
/// ocurrencia pasa a ser la raíz (no se borran las ocurrencias).
#[utoipa::path(delete, path = "/todos/{id}", tag = "todos", params(("id" = String, Path)),
    responses((status = 204), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn delete_todo(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    require_internal(&p)?;
    let mut tx = state.pool.begin().await?;
    let r = delete_in_tx(&mut tx, &p, &id).await;
    finish_tx(tx, r).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_in_tx(tx: &mut PgConnection, p: &Principal, id: &str) -> AppResult<()> {
    let row = authorize(tx, p, id, Action::Delete, true).await?;
    // Promover la primera ocurrencia a raíz de la serie.
    let new_root: Option<String> = sqlx::query_scalar(
        "SELECT id FROM todos WHERE parent_todo_id = $1 AND org_id = $2
         ORDER BY due_at ASC NULLS LAST, created_at, id LIMIT 1",
    )
    .bind(id)
    .bind(&p.org_id)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some(nr) = &new_root {
        sqlx::query("UPDATE todos SET parent_todo_id = NULL WHERE id = $1")
            .bind(nr)
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE todos SET parent_todo_id = $2 WHERE parent_todo_id = $1")
            .bind(id)
            .bind(nr)
            .execute(&mut *tx)
            .await?;
    }
    sqlx::query("DELETE FROM todos WHERE id = $1 AND org_id = $2")
        .bind(id)
        .bind(&p.org_id)
        .execute(&mut *tx)
        .await?;
    activity::record(
        tx,
        p,
        Entry {
            entity_type: "todo",
            entity_id: id,
            action: "deleted",
            before: Some(row.snapshot()),
            after: None,
            reason: None,
        },
    )
    .await?;
    portal::notify_visibility_change(tx, &p.org_id, id, row.portal_client(), None).await?;
    Ok(())
}

/// Línea de tiempo de transiciones (dueño, superiores o ADMIN), de la más reciente a la más antigua.
#[utoipa::path(get, path = "/todos/{id}/events", tag = "todos", params(("id" = String, Path)),
    responses((status = 200, body = Vec<TodoEventView>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn list_events(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<TodoEventView>>> {
    require_internal(&p)?;
    let mut conn = state.pool.acquire().await?;
    authorize(&mut conn, &p, &id, Action::Read, false).await?;
    let rows: Vec<EventRow> = sqlx::query_as(
        "SELECT e.id, e.type, e.actor_id, u.name, e.reason, e.created_at
             FROM todo_events e LEFT JOIN users u ON u.id = e.actor_id
             WHERE e.todo_id = $1
             ORDER BY e.created_at DESC, e.id DESC
             LIMIT 500",
    )
    .bind(&id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(
        rows.into_iter()
            .map(
                |EventRow(id, kind, actor_id, actor_name, reason, created_at)| TodoEventView {
                    id,
                    kind,
                    actor: actor_id.map(|id| ActorRef {
                        id,
                        name: actor_name.unwrap_or_default(),
                    }),
                    reason,
                    created_at,
                },
            )
            .collect(),
    ))
}

/// Transición de estado con motivo opcional: `start` | `pause` | `complete` | `reopen` | `cancel`.
///
/// - start: PENDING → IN_PROGRESS
/// - pause: IN_PROGRESS → PENDING
/// - complete: PENDING/IN_PROGRESS → COMPLETED (si es recurrente, crea la siguiente ocurrencia)
/// - reopen: COMPLETED/CANCELLED → PENDING
/// - cancel: PENDING/IN_PROGRESS → CANCELLED
#[utoipa::path(post, path = "/todos/{id}/{action}", tag = "todos",
    params(("id" = String, Path), ("action" = String, Path, description = "start | pause | complete | reopen | cancel")),
    request_body(content = Option<TransitionInput>, description = "Motivo opcional"),
    responses((status = 200, body = TransitionResult), (status = 400, body = ErrorBody), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody), (status = 409, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn transition(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, action)): Path<(String, String)>,
    body: Option<Json<TransitionInput>>,
) -> AppResult<Json<TransitionResult>> {
    require_internal(&p)?;
    let (from, to, event, verb): (&[&str], &str, &str, &str) = match action.as_str() {
        "start" => (&["PENDING"], "IN_PROGRESS", "STARTED", "started"),
        "pause" => (&["IN_PROGRESS"], "PENDING", "PAUSED", "paused"),
        "complete" => (
            &["PENDING", "IN_PROGRESS"],
            "COMPLETED",
            "COMPLETED",
            "completed",
        ),
        "reopen" => (
            &["COMPLETED", "CANCELLED"],
            "PENDING",
            "REOPENED",
            "reopened",
        ),
        "cancel" => (
            &["PENDING", "IN_PROGRESS"],
            "CANCELLED",
            "CANCELLED",
            "cancelled",
        ),
        _ => return Err(AppError::NotFound),
    };
    let reason = body
        .and_then(|Json(b)| b.reason)
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty());
    if reason
        .as_ref()
        .is_some_and(|r| r.chars().count() > REASON_MAX)
    {
        return Err(AppError::bad_request(format!(
            "el motivo admite como máximo {REASON_MAX} caracteres"
        )));
    }

    // La siguiente ocurrencia (CPU, con límite de tiempo) se calcula **antes** de bloquear la
    // fila; dentro de la transacción solo se comprueba que la serie no cambió entretanto.
    let plan = {
        let mut conn = state.pool.acquire().await?;
        let pre = authorize(&mut conn, &p, &id, Action::Execute, false).await?;
        if to == "COMPLETED" && pre.rrule.is_some() {
            Some(plan_next_occurrence(&mut conn, &p, &pre).await?)
        } else {
            None
        }
    };

    let mut tx = state.pool.begin().await?;
    let r = transition_in_tx(
        &mut tx,
        &p,
        &id,
        TransitionSpec {
            action: &action,
            from,
            to,
            event,
            verb,
            reason: reason.as_deref(),
        },
        plan,
    )
    .await;
    Ok(Json(finish_tx(tx, r).await?))
}

struct TransitionSpec<'a> {
    action: &'a str,
    from: &'a [&'a str],
    to: &'a str,
    event: &'a str,
    verb: &'a str,
    reason: Option<&'a str>,
}

async fn transition_in_tx(
    tx: &mut PgConnection,
    p: &Principal,
    id: &str,
    t: TransitionSpec<'_>,
    plan: Option<NextPlan>,
) -> AppResult<TransitionResult> {
    let row = authorize(tx, p, id, Action::Execute, true).await?;
    if !t.from.contains(&row.status.as_str()) {
        return Err(AppError::Conflict(format!(
            "no se puede aplicar «{}» a una actividad en estado {}",
            t.action, row.status
        )));
    }
    sqlx::query(
        "UPDATE todos SET status = $3,
                completed_at = CASE WHEN $3 = 'COMPLETED' THEN now() WHEN $3 = 'PENDING' THEN NULL ELSE completed_at END
         WHERE id = $1 AND org_id = $2",
    )
    .bind(id)
    .bind(&p.org_id)
    .bind(t.to)
    .execute(&mut *tx)
    .await?;
    insert_event(tx, id, t.event, p, t.reason).await?;
    activity::record(
        tx,
        p,
        Entry {
            entity_type: "todo",
            entity_id: id,
            action: t.verb,
            before: Some(json!({ "status": row.status })),
            after: Some(json!({ "status": t.to })),
            reason: t.reason,
        },
    )
    .await?;
    if let Some(client) = row.portal_client() {
        portal::notify(tx, &p.org_id, client, portal::PortalEventKind::Upsert, id).await?;
    }

    let mut next_id = None;
    if t.to == "COMPLETED" && row.rrule.is_some() {
        let plan = match plan {
            Some(plan) if plan.matches(tx, p, &row).await? => plan,
            _ => {
                return Err(AppError::Conflict(
                    "la actividad cambió mientras se completaba; vuelve a intentarlo".into(),
                ));
            }
        };
        next_id = create_next_occurrence(tx, p, &row, plan).await?;
    }

    let todo = fetch_view(tx, p, id).await?;
    let next_occurrence = match next_id {
        Some(nid) => Some(fetch_view(tx, p, &nid).await?),
        None => None,
    };
    Ok(TransitionResult {
        todo,
        next_occurrence,
    })
}

/// Siguiente ocurrencia calculada sin bloqueos, con los datos de la serie que se usaron.
struct NextPlan {
    rrule: Option<String>,
    rrule_until: Option<Ts>,
    due_at: Option<Ts>,
    parent_todo_id: Option<String>,
    root_id: String,
    root_due_at: Option<Ts>,
    next: Option<Ts>,
}

impl NextPlan {
    /// ¿Sigue valiendo el cálculo para la fila ya bloqueada?
    async fn matches(
        &self,
        conn: &mut PgConnection,
        p: &Principal,
        row: &TodoRow,
    ) -> AppResult<bool> {
        if self.rrule != row.rrule
            || self.rrule_until != row.rrule_until
            || self.due_at != row.due_at
            || self.parent_todo_id != row.parent_todo_id
        {
            return Ok(false);
        }
        Ok(root_series_start(conn, p, &self.root_id, row).await?.0 == self.root_due_at)
    }
}

/// Inicio de la serie (vencimiento y creación de la raíz; si la raíz ya no existe, la fila).
async fn root_series_start(
    conn: &mut PgConnection,
    p: &Principal,
    root_id: &str,
    row: &TodoRow,
) -> AppResult<(Option<Ts>, Ts)> {
    let root: Option<(Option<Ts>, Ts)> =
        sqlx::query_as("SELECT due_at, created_at FROM todos WHERE id = $1 AND org_id = $2")
            .bind(root_id)
            .bind(&p.org_id)
            .fetch_optional(&mut *conn)
            .await?;
    Ok(root.unwrap_or((row.due_at, row.created_at)))
}

/// Calcula (fuera de cualquier bloqueo) la siguiente ocurrencia de la serie de `row`.
async fn plan_next_occurrence(
    conn: &mut PgConnection,
    p: &Principal,
    row: &TodoRow,
) -> AppResult<NextPlan> {
    let root_id = row.parent_todo_id.clone().unwrap_or_else(|| row.id.clone());
    let (dtstart, anchor) = root_series_start(conn, p, &root_id, row).await?;
    let now = Ts::now();
    let after = row.due_at.map_or(now, |d| d.max(now));
    let next = match &row.rrule {
        Some(rule) => recurrence::next_occurrence_after_bounded(
            rule,
            dtstart.map(|d| d.0),
            anchor.0,
            row.rrule_until.map(|u| u.0),
            after.0,
        )
        .await
        .map(Ts),
        None => None,
    };
    Ok(NextPlan {
        rrule: row.rrule.clone(),
        rrule_until: row.rrule_until,
        due_at: row.due_at,
        parent_todo_id: row.parent_todo_id.clone(),
        root_id,
        root_due_at: dtstart,
        next,
    })
}

/// Crea la siguiente ocurrencia de una serie (parent_todo_id = raíz). Idempotente: si ya
/// existe una ocurrencia de la serie con esa fecha, no crea otra.
async fn create_next_occurrence(
    conn: &mut PgConnection,
    p: &Principal,
    row: &TodoRow,
    plan: NextPlan,
) -> AppResult<Option<String>> {
    let root_id = plan.root_id;
    let Some(next) = plan.next else {
        return Ok(None);
    };
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM todos WHERE org_id = $1 AND due_at = $2
                         AND (parent_todo_id = $3 OR id = $3) AND id <> $4)",
    )
    .bind(&p.org_id)
    .bind(next)
    .bind(&root_id)
    .bind(&row.id)
    .fetch_one(&mut *conn)
    .await?;
    if exists {
        return Ok(None);
    }
    // La alarma conserva la misma antelación respecto del vencimiento.
    let alarm_at = match (row.alarm_at, row.due_at) {
        (Some(a), Some(d)) => next.0.checked_sub(d.0.duration_since(a.0)).ok().map(Ts),
        _ => None,
    };
    let f = Fields {
        title: row.title.clone(),
        description: row.description.clone(),
        priority: row.priority,
        due_at: Some(next),
        alarm_at,
        rrule: row.rrule.clone(),
        rrule_until: row.rrule_until,
        process_id: row.process_id.clone(),
        visible_to_client: row.visible_to_client,
        client_id: row.client_id.clone(),
    };
    // La ocurrencia pertenece al dueño de la serie (que es quien completa: solo el dueño ejecuta).
    let nid = insert_todo(conn, p, &f, "PENDING", Some(&root_id)).await?;
    sqlx::query("INSERT INTO todo_tags (todo_id, tag_id) SELECT $1, tag_id FROM todo_tags WHERE todo_id = $2")
        .bind(&nid)
        .bind(&row.id)
        .execute(&mut *conn)
        .await?;
    insert_event(conn, &nid, "CREATED", p, None).await?;
    let new_row = load_row(conn, &p.org_id, &nid, false)
        .await?
        .ok_or(AppError::NotFound)?;
    activity::record(
        conn,
        p,
        Entry {
            entity_type: "todo",
            entity_id: &nid,
            action: "created",
            before: None,
            after: Some(new_row.snapshot()),
            reason: Some("recurrence"),
        },
    )
    .await?;
    portal::notify_visibility_change(conn, &p.org_id, &nid, None, new_row.portal_client()).await?;
    Ok(Some(nid))
}
