//! Procesos: árbol visible, detalle, creación, edición con versiones (instantánea
//! completa antes de cada cambio de contenido), diff y restauración, jerarquía y orden
//! trazados (`moved` / `reordered`), borrado y línea de tiempo.
//!
//! Visibilidad (ver `kimeku_authz`): un proceso sin áreas lo ve toda la organización;
//! con áreas, solo sus miembros, su autor y los ADMIN. `CLIENT` solo ve los procesos
//! compartidos con su cliente y nunca escribe. Lo no visible responde 404.

use std::collections::{HashMap, HashSet};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use kimeku_authz::{Action, Kind, Principal, ProcessInfo, Resource, Role, can};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::attachments::{self, AttachmentView, Parent};
use crate::auth::Auth;
use crate::domain::flows::store::finish_tx;
use crate::domain::processes::diff::{FieldChange, before_after, field_diff};
use crate::domain::processes::steps::{self, ProcessStep};
use crate::domain::processes::{
    ApiJson, CodeBlockSnapshot, MAX_ID_LEN, OrgTable, ProcessSnapshot, children_ids, clamp_limit,
    ensure_in_org, filter_in_org, id_list, load_info, load_snapshot, lock_tree, map_cycle,
    optional_text, required_text, rfc3339, subtree_ids, visible_info, write_positions,
};
use crate::error::ErrorBody;
use crate::routes::activity::{ActivityPage, Filter};
use crate::{AppError, AppResult, AppState};

pub const MAX_TITLE: usize = 200;
pub const MAX_DESCRIPTION: usize = 100_000;
pub const MAX_NOTE: usize = 500;
pub const MAX_CODE_BLOCKS: usize = 50;
pub const MAX_CODE: usize = 200_000;
pub const MAX_LANGUAGE: usize = 50;
pub const MAX_PATH: usize = 500;
pub const MAX_CODE_DESCRIPTION: usize = 2_000;
pub const MAX_REORDER: usize = 500;
pub const MAX_QUERY: usize = 200;
/// Máximo de procesos que devuelve la lista (con `truncated` si hay más).
pub const MAX_LIST: usize = 5_000;
/// Máximo de procesos (el propio y descendientes) en la línea de tiempo con `includeChildren`.
pub const MAX_TIMELINE_PROCESSES: usize = 500;

const ENTITY: &str = "process";
/// Entidad de las entradas `reordered` de la raíz del árbol (id = organización).
const ROOT_ENTITY: &str = "process_root";

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_processes, create_process))
        .routes(routes!(get_process, update_process, delete_process))
        .routes(routes!(move_process))
        .routes(routes!(reorder_processes))
        .routes(routes!(list_versions))
        .routes(routes!(get_version))
        .routes(routes!(diff_versions))
        .routes(routes!(restore_version))
        .routes(routes!(process_activity))
}

// ───────────────────────── Tipos de la API ─────────────────────────

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ListQuery {
    /// Filtro por título (sin distinguir mayúsculas ni tildes).
    pub q: Option<String>,
}

/// Proceso en la lista plana (el árbol se arma con `parentId` + `position`).
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProcessListItem {
    pub id: String,
    pub title: String,
    /// `null` en la raíz o si el padre no es visible para quien consulta.
    pub parent_id: Option<String>,
    pub position: i32,
    pub version: i32,
    pub updated_at: String,
    pub area_ids: Vec<String>,
    pub client_ids: Vec<String>,
    pub tag_ids: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProcessList {
    /// Ordenados por padre y posición.
    pub items: Vec<ProcessListItem>,
    /// `true` si la organización tiene más procesos de los que se devuelven (máx. 5000).
    pub truncated: bool,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct NamedRef {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TagRef {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct CodeBlockView {
    pub id: String,
    pub language: String,
    pub path: Option<String>,
    pub code: String,
    pub description: Option<String>,
    pub position: i32,
    /// SHA del archivo en el repositorio (lo mantiene la integración Git).
    pub last_sha: Option<String>,
    pub last_commit_sha: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProcessRef {
    pub id: String,
    pub title: String,
    pub position: i32,
}

/// Detalle de un proceso.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ProcessDetail {
    pub id: String,
    pub title: String,
    /// Markdown.
    pub description: Option<String>,
    pub steps: Vec<ProcessStep>,
    /// `null` en la raíz o si el padre no es visible.
    pub parent_id: Option<String>,
    pub position: i32,
    pub version: i32,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
    /// Vacío para `CLIENT`.
    pub areas: Vec<NamedRef>,
    /// Para `CLIENT`, solo su propio cliente.
    pub clients: Vec<NamedRef>,
    pub tags: Vec<TagRef>,
    /// Vacío para `CLIENT`.
    pub code_blocks: Vec<CodeBlockView>,
    pub attachments: Vec<AttachmentView>,
    /// Hijos visibles, en orden.
    pub children: Vec<ProcessRef>,
    /// Ancestros visibles, de la raíz al padre.
    pub breadcrumbs: Vec<ProcessRef>,
    /// Si quien consulta puede editarlo.
    pub can_edit: bool,
    /// Si quien consulta puede borrarlo (ADMIN).
    pub can_delete: bool,
}

/// Bloque de código en una creación/edición. Con `id` se actualiza un bloque existente
/// del proceso; sin `id` se crea uno nuevo. Los bloques que no se envían se eliminan.
#[derive(Debug, Clone, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CodeBlockInput {
    pub id: Option<String>,
    pub language: String,
    /// Ruta relativa dentro del repositorio vinculado (sin `..` ni `/` inicial).
    pub path: Option<String>,
    #[serde(default)]
    pub code: String,
    pub description: Option<String>,
    /// Por defecto, el índice en la lista.
    pub position: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateProcess {
    pub title: String,
    pub description: Option<String>,
    #[serde(default)]
    pub steps: Vec<ProcessStep>,
    /// Padre (visible y editable); se agrega al final de sus hijos.
    pub parent_id: Option<String>,
    #[serde(default)]
    pub area_ids: Vec<String>,
    #[serde(default)]
    pub client_ids: Vec<String>,
    #[serde(default)]
    pub tag_ids: Vec<String>,
    #[serde(default)]
    pub code_blocks: Vec<CodeBlockInput>,
    /// Archivos pendientes subidos por quien crea.
    #[serde(default)]
    pub file_ids: Vec<String>,
}

/// Edición parcial: los campos ausentes no cambian. `description: ""` la borra.
#[derive(Debug, Default, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateProcess {
    pub title: Option<String>,
    pub description: Option<String>,
    pub steps: Option<Vec<ProcessStep>>,
    pub area_ids: Option<Vec<String>>,
    pub client_ids: Option<Vec<String>>,
    pub tag_ids: Option<Vec<String>>,
    /// Lista completa de bloques (reemplaza la actual).
    pub code_blocks: Option<Vec<CodeBlockInput>>,
    #[serde(default)]
    pub attach_file_ids: Vec<String>,
    #[serde(default)]
    pub detach_file_ids: Vec<String>,
    /// Motivo del cambio (queda en la versión y en la línea de tiempo).
    pub note: Option<String>,
    /// Si se envía y no coincide con la versión actual → 409 (edición concurrente).
    pub expected_version: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MoveProcess {
    /// Nuevo padre (`null` = raíz).
    pub parent_id: Option<String>,
    /// Posición entre los hermanos (por defecto, al final).
    pub position: Option<i32>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct MoveResult {
    pub id: String,
    pub parent_id: Option<String>,
    pub position: i32,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReorderProcesses {
    /// Padre cuyos hijos se reordenan (`null` = raíz).
    pub parent_id: Option<String>,
    /// Nuevo orden. Deben ser hijos de ese padre y editables; los hijos no incluidos
    /// conservan su lugar.
    pub ordered_ids: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReorderResult {
    pub parent_id: Option<String>,
    pub items: Vec<MoveResult>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
#[schema(as = ProcessVersionSummary)]
pub struct VersionSummary {
    pub version: i32,
    pub note: Option<String>,
    pub edited_by: Option<String>,
    pub edited_by_name: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionList {
    /// Versión vigente (no está en `items`; se consulta igual con `/versions/{v}`).
    pub current_version: i32,
    /// Versiones anteriores, de la más reciente a la más antigua.
    pub items: Vec<VersionSummary>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
#[schema(as = ProcessVersionDetail)]
pub struct VersionDetail {
    pub version: i32,
    pub current: bool,
    pub note: Option<String>,
    pub edited_by: Option<String>,
    pub created_at: Option<String>,
    pub data: ProcessSnapshot,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionDiff {
    pub from: i32,
    pub to: i32,
    pub changes: Vec<FieldChange>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct TimelineQuery {
    /// Incluir la actividad de los descendientes visibles.
    #[serde(default)]
    pub include_children: bool,
    pub limit: Option<i64>,
    pub cursor: Option<i64>,
}

// ───────────────────────── Utilidades ─────────────────────────

fn process_kind(p: &Principal) -> Resource {
    Resource::Kind {
        org_id: p.org_id.clone(),
        kind: Kind::Process,
    }
}

/// Fila con datos de pertenencia (para filtrar visibilidad con `can`).
#[derive(Debug, sqlx::FromRow)]
struct ProcRow {
    id: String,
    title: String,
    parent_id: Option<String>,
    position: i32,
    version: i32,
    updated_at: String,
    created_by: Option<String>,
    area_ids: Vec<String>,
    client_ids: Vec<String>,
    tag_ids: Vec<String>,
    matches: bool,
}

impl ProcRow {
    fn info(&self, org_id: &str) -> ProcessInfo {
        ProcessInfo {
            org_id: org_id.to_owned(),
            created_by: self.created_by.clone(),
            area_ids: self.area_ids.clone(),
            client_ids: self.client_ids.clone(),
        }
    }
    fn readable(&self, p: &Principal) -> bool {
        can(p, Action::Read, &Resource::Process(self.info(&p.org_id))).is_ok()
    }
}

macro_rules! proc_select {
    () => {
        concat!(
            "SELECT p.id, p.title, p.parent_id, p.position, p.version, ",
            rfc3339!("p.updated_at"),
            " AS updated_at, p.created_by,
             COALESCE((SELECT array_agg(area_id ORDER BY area_id) FROM process_areas WHERE process_id = p.id), '{}') AS area_ids,
             COALESCE((SELECT array_agg(client_id ORDER BY client_id) FROM process_clients WHERE process_id = p.id), '{}') AS client_ids,
             COALESCE((SELECT array_agg(tag_id ORDER BY tag_id) FROM process_tags WHERE process_id = p.id), '{}') AS tag_ids,"
        )
    };
}

/// Escapa `%`, `_` y `\` para un patrón LIKE.
fn like_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn ensure_internal(p: &Principal) -> Result<(), AppError> {
    if p.role == Role::Client {
        return Err(AppError::Forbidden);
    }
    Ok(())
}

/// Autoriza `action` sobre el proceso **sin tomar bloqueos** (404 si no es visible, 403 si
/// no tiene permiso). Se usa antes de bloquear, y se repite ya con el bloqueo tomado.
async fn preauthorize(
    state: &AppState,
    p: &Principal,
    id: &str,
    action: Action,
) -> Result<(), AppError> {
    let mut conn = state.pool.acquire().await?;
    let info = visible_info(&mut conn, p, id).await?;
    can(p, action, &Resource::Process(info))?;
    Ok(())
}

/// ¿Puede `p` leer una versión cuya instantánea tenía `snap_area_ids`? Además de las reglas
/// actuales (ya comprobadas), debe poder verla con las áreas que tenía entonces (ADMIN
/// siempre puede).
fn snapshot_readable(p: &Principal, info: &ProcessInfo, snap_area_ids: &[String]) -> bool {
    let then = ProcessInfo {
        area_ids: snap_area_ids.to_vec(),
        ..info.clone()
    };
    can(p, Action::Read, &Resource::Process(then)).is_ok()
}

/// Áreas registradas en un `before`/`after` de la línea de tiempo (si las hay).
fn logged_area_ids(v: Option<&serde_json::Value>) -> Option<Vec<String>> {
    let arr = v?.get("areaIds")?.as_array()?;
    Some(
        arr.iter()
            .filter_map(|x| x.as_str().map(str::to_owned))
            .collect(),
    )
}

/// Bloquea la fila del proceso (de la organización) hasta el fin de la transacción.
async fn lock_row(conn: &mut PgConnection, org_id: &str, id: &str) -> Result<(), AppError> {
    if id.len() > MAX_ID_LEN {
        return Err(AppError::NotFound);
    }
    sqlx::query_scalar::<_, i32>(
        "SELECT 1 FROM processes WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(org_id)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(AppError::NotFound)?;
    Ok(())
}

fn validate_code_path(path: &str) -> Result<(), AppError> {
    let bad = path.chars().count() > MAX_PATH
        || path.starts_with('/')
        || path.contains('\\')
        || path.chars().any(char::is_control)
        || path.split('/').any(|seg| seg == ".." || seg == ".");
    if bad {
        return Err(AppError::bad_request(
            "codeBlocks: ruta no válida (relativa, sin '..' y de máx. 500 caracteres)",
        ));
    }
    Ok(())
}

/// Bloque validado listo para escribir.
struct CleanBlock {
    id: Option<String>,
    language: String,
    path: Option<String>,
    code: String,
    description: Option<String>,
    position: i32,
}

fn clean_blocks(blocks: &[CodeBlockInput]) -> Result<Vec<CleanBlock>, AppError> {
    if blocks.len() > MAX_CODE_BLOCKS {
        return Err(AppError::bad_request(format!(
            "codeBlocks: máximo {MAX_CODE_BLOCKS} bloques"
        )));
    }
    let mut seen = HashSet::new();
    blocks
        .iter()
        .enumerate()
        .map(|(i, b)| {
            if let Some(id) = &b.id
                && (id.is_empty() || id.len() > MAX_ID_LEN || !seen.insert(id.clone()))
            {
                return Err(AppError::bad_request("codeBlocks: id repetido o no válido"));
            }
            let path = optional_text(b.path.as_deref(), "codeBlocks.path", MAX_PATH)?;
            if let Some(p) = &path {
                validate_code_path(p)?;
            }
            if b.code.chars().count() > MAX_CODE {
                return Err(AppError::bad_request(format!(
                    "codeBlocks.code: máximo {MAX_CODE} caracteres"
                )));
            }
            Ok(CleanBlock {
                id: b.id.clone(),
                language: required_text(&b.language, "codeBlocks.language", MAX_LANGUAGE)?,
                path,
                code: b.code.clone(),
                description: optional_text(
                    b.description.as_deref(),
                    "codeBlocks.description",
                    MAX_CODE_DESCRIPTION,
                )?,
                position: b.position.unwrap_or(i as i32).max(0),
            })
        })
        .collect()
}

/// Cambio de contenido ya validado (`None` = no cambia).
#[derive(Default)]
struct ContentChange {
    title: Option<String>,
    description: Option<Option<String>>,
    steps: Option<Vec<ProcessStep>>,
    area_ids: Option<Vec<String>>,
    client_ids: Option<Vec<String>>,
    tag_ids: Option<Vec<String>>,
    code_blocks: Option<Vec<CleanBlock>>,
    attach: Vec<String>,
    detach: Vec<String>,
}

/// Valida contra la BD los ids referenciados por el cambio (misma organización).
async fn check_refs(
    conn: &mut PgConnection,
    org_id: &str,
    c: &ContentChange,
) -> Result<(), AppError> {
    if let Some(ids) = &c.area_ids {
        ensure_in_org(conn, org_id, OrgTable::Areas, ids, "areaIds").await?;
    }
    if let Some(ids) = &c.client_ids {
        ensure_in_org(conn, org_id, OrgTable::Clients, ids, "clientIds").await?;
    }
    if let Some(ids) = &c.tag_ids {
        ensure_in_org(conn, org_id, OrgTable::Tags, ids, "tagIds").await?;
    }
    if let Some(s) = &c.steps {
        let users = steps::responsible_user_ids(s);
        ensure_in_org(
            conn,
            org_id,
            OrgTable::InternalUsers,
            &users,
            "steps.responsibleUserId",
        )
        .await?;
    }
    Ok(())
}

async fn replace_links(
    conn: &mut PgConnection,
    id: &str,
    table: OrgTable,
    ids: &[String],
) -> Result<(), AppError> {
    let (del, ins) = match table {
        OrgTable::Areas => (
            "DELETE FROM process_areas WHERE process_id = $1",
            "INSERT INTO process_areas (process_id, area_id) SELECT $1, unnest($2::text[])",
        ),
        OrgTable::Clients => (
            "DELETE FROM process_clients WHERE process_id = $1",
            "INSERT INTO process_clients (process_id, client_id) SELECT $1, unnest($2::text[])",
        ),
        OrgTable::Tags => (
            "DELETE FROM process_tags WHERE process_id = $1",
            "INSERT INTO process_tags (process_id, tag_id) SELECT $1, unnest($2::text[])",
        ),
        OrgTable::InternalUsers => {
            return Err(AppError::Internal(anyhow::anyhow!("tabla no válida")));
        }
    };
    sqlx::query(del).bind(id).execute(&mut *conn).await?;
    if !ids.is_empty() {
        sqlx::query(ins)
            .bind(id)
            .bind(ids)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

async fn write_blocks(
    conn: &mut PgConnection,
    id: &str,
    blocks: &[CleanBlock],
) -> Result<(), AppError> {
    let existing: Vec<String> =
        sqlx::query_scalar("SELECT id FROM process_code_blocks WHERE process_id = $1")
            .bind(id)
            .fetch_all(&mut *conn)
            .await?;
    let existing: HashSet<String> = existing.into_iter().collect();
    let keep: Vec<String> = blocks.iter().filter_map(|b| b.id.clone()).collect();
    if keep.iter().any(|k| !existing.contains(k)) {
        return Err(AppError::bad_request(
            "codeBlocks: uno o más ids no pertenecen a este proceso",
        ));
    }
    sqlx::query("DELETE FROM process_code_blocks WHERE process_id = $1 AND NOT (id = ANY($2))")
        .bind(id)
        .bind(&keep)
        .execute(&mut *conn)
        .await?;
    for b in blocks {
        match &b.id {
            Some(bid) => {
                // Si cambia la ruta, el SHA conocido ya no corresponde al archivo.
                sqlx::query(
                    "UPDATE process_code_blocks SET
                        last_sha = CASE WHEN path IS DISTINCT FROM $3 THEN NULL ELSE last_sha END,
                        last_commit_sha = CASE WHEN path IS DISTINCT FROM $3 THEN NULL ELSE last_commit_sha END,
                        language = $2, path = $3, cached_code = $4, description = $5, position = $6
                     WHERE id = $1 AND process_id = $7",
                )
                .bind(bid)
                .bind(&b.language)
                .bind(&b.path)
                .bind(&b.code)
                .bind(&b.description)
                .bind(b.position)
                .bind(id)
                .execute(&mut *conn)
                .await?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO process_code_blocks (process_id, language, path, cached_code, description, position)
                     VALUES ($1, $2, $3, $4, $5, $6)",
                )
                .bind(id)
                .bind(&b.language)
                .bind(&b.path)
                .bind(&b.code)
                .bind(&b.description)
                .bind(b.position)
                .execute(&mut *conn)
                .await?;
            }
        }
    }
    Ok(())
}

/// Aplica un cambio de contenido (sin tocar la versión).
async fn apply_content(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
    c: &ContentChange,
) -> Result<(), AppError> {
    let steps_json = c
        .steps
        .as_ref()
        .map(|s| serde_json::to_value(s).unwrap_or_else(|_| json!([])));
    sqlx::query(
        "UPDATE processes SET
            title = COALESCE($3, title),
            description = CASE WHEN $4 THEN $5 ELSE description END,
            steps = COALESCE($6, steps)
         WHERE id = $1 AND org_id = $2",
    )
    .bind(id)
    .bind(&p.org_id)
    .bind(&c.title)
    .bind(c.description.is_some())
    .bind(c.description.clone().flatten())
    .bind(steps_json)
    .execute(&mut *conn)
    .await?;
    if let Some(ids) = &c.area_ids {
        replace_links(conn, id, OrgTable::Areas, ids).await?;
    }
    if let Some(ids) = &c.client_ids {
        replace_links(conn, id, OrgTable::Clients, ids).await?;
    }
    if let Some(ids) = &c.tag_ids {
        replace_links(conn, id, OrgTable::Tags, ids).await?;
    }
    if let Some(blocks) = &c.code_blocks {
        write_blocks(conn, id, blocks).await?;
    }
    if !c.detach.is_empty() {
        attachments::detach(conn, Parent::Process(id), &c.detach).await?;
    }
    if !c.attach.is_empty() {
        attachments::attach(conn, p, Parent::Process(id), &c.attach).await?;
    }
    Ok(())
}

/// Guarda la instantánea `before` como versión `version`, incrementa la versión y
/// registra la actividad (`updated` / `restored`). Devuelve la nueva versión.
#[allow(clippy::too_many_arguments)]
async fn commit_version(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
    version: i32,
    before: &ProcessSnapshot,
    after: &ProcessSnapshot,
    action: &str,
    note: Option<&str>,
    extra: Option<serde_json::Value>,
) -> Result<i32, AppError> {
    sqlx::query(
        "INSERT INTO process_versions (process_id, version, data, note, edited_by)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(version)
    .bind(before.to_value())
    .bind(note)
    .bind(&p.user_id)
    .execute(&mut *conn)
    .await?;
    let new_version: i32 = sqlx::query_scalar(
        "UPDATE processes SET version = version + 1, updated_by = $3
         WHERE id = $1 AND org_id = $2 RETURNING version",
    )
    .bind(id)
    .bind(&p.org_id)
    .bind(&p.user_id)
    .fetch_one(&mut *conn)
    .await?;
    let (mut b, mut a) = before_after(&before.content_value(), &after.content_value());
    b["version"] = json!(version);
    a["version"] = json!(new_version);
    if let (Some(extra), Some(m)) = (extra, a.as_object_mut())
        && let Some(e) = extra.as_object()
    {
        m.extend(e.clone());
    }
    activity::record(
        conn,
        p,
        Entry {
            entity_type: ENTITY,
            entity_id: id,
            action,
            before: Some(b),
            after: Some(a),
            reason: note,
        },
    )
    .await?;
    Ok(new_version)
}

/// Detalle visible para `p` (se asume que ya se comprobó que puede leerlo).
async fn load_detail(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
    info: &ProcessInfo,
) -> Result<ProcessDetail, AppError> {
    #[allow(clippy::type_complexity)]
    let row: (
        String,
        Option<String>,
        serde_json::Value,
        Option<String>,
        i32,
        i32,
        Option<String>,
        Option<String>,
        String,
        String,
    ) = sqlx::query_as(concat!(
        "SELECT title, description, steps, parent_id, position, version, created_by, updated_by, ",
        rfc3339!("created_at"),
        ", ",
        rfc3339!("updated_at"),
        " FROM processes WHERE id = $1 AND org_id = $2"
    ))
    .bind(id)
    .bind(&p.org_id)
    .fetch_one(&mut *conn)
    .await?;
    let is_client = p.role == Role::Client;

    let areas: Vec<NamedRef> = if is_client {
        vec![]
    } else {
        sqlx::query_as(
            "SELECT a.id, a.name FROM process_areas pa JOIN areas a ON a.id = pa.area_id
             WHERE pa.process_id = $1 AND a.org_id = $2 ORDER BY a.name, a.id",
        )
        .bind(id)
        .bind(&p.org_id)
        .fetch_all(&mut *conn)
        .await?
    };
    let mut clients: Vec<NamedRef> = sqlx::query_as(
        "SELECT c.id, c.name FROM process_clients pc JOIN clients c ON c.id = pc.client_id
         WHERE pc.process_id = $1 AND c.org_id = $2 ORDER BY c.name, c.id",
    )
    .bind(id)
    .bind(&p.org_id)
    .fetch_all(&mut *conn)
    .await?;
    if is_client {
        clients.retain(|c| Some(&c.id) == p.client_id.as_ref());
    }
    let tags: Vec<TagRef> = if is_client {
        vec![]
    } else {
        sqlx::query_as(
            "SELECT t.id, t.name, t.color FROM process_tags pt JOIN tags t ON t.id = pt.tag_id
             WHERE pt.process_id = $1 AND t.org_id = $2 ORDER BY t.name",
        )
        .bind(id)
        .bind(&p.org_id)
        .fetch_all(&mut *conn)
        .await?
    };
    let code_blocks: Vec<CodeBlockView> = if is_client {
        vec![]
    } else {
        sqlx::query_as(
            "SELECT id, language, path, cached_code AS code, description, position, last_sha, last_commit_sha
             FROM process_code_blocks WHERE process_id = $1 ORDER BY position, id",
        )
        .bind(id)
        .fetch_all(&mut *conn)
        .await?
    };
    let attachments = attachments::list(conn, Parent::Process(id)).await?;

    let children: Vec<ProcRow> = sqlx::query_as(concat!(
        proc_select!(),
        " true AS matches FROM processes p WHERE p.org_id = $1 AND p.parent_id = $2
          ORDER BY p.position, p.created_at, p.id"
    ))
    .bind(&p.org_id)
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let children = children
        .into_iter()
        .filter(|c| c.readable(p))
        .map(|c| ProcessRef {
            id: c.id,
            title: c.title,
            position: c.position,
        })
        .collect();

    // Ancestros: del padre hacia la raíz; se corta en el primero no visible.
    let ancestors: Vec<ProcRow> = sqlx::query_as(concat!(
        "WITH RECURSIVE up(id, parent_id, depth) AS (
             SELECT id, parent_id, 0 FROM processes WHERE id = $2 AND org_id = $1
             UNION ALL
             SELECT q.id, q.parent_id, up.depth + 1 FROM processes q JOIN up ON q.id = up.parent_id
             WHERE q.org_id = $1 AND up.depth < 1000
         ) ",
        proc_select!(),
        " true AS matches FROM up JOIN processes p ON p.id = up.id WHERE up.depth > 0 ORDER BY up.depth"
    ))
    .bind(&p.org_id)
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    let mut breadcrumbs = Vec::new();
    for a in ancestors {
        if !a.readable(p) {
            break;
        }
        breadcrumbs.push(ProcessRef {
            id: a.id,
            title: a.title,
            position: a.position,
        });
    }
    breadcrumbs.reverse();
    let parent_visible =
        row.3.is_some() && breadcrumbs.last().map(|b| Some(&b.id) == row.3.as_ref()) == Some(true);

    let hide_authors = is_client;
    let mut steps: Vec<ProcessStep> = serde_json::from_value(row.2).unwrap_or_default();
    if is_client {
        // Responsables internos: no se muestran al cliente.
        for s in &mut steps {
            s.responsible_user_id = None;
            s.responsible_role = None;
        }
    }
    Ok(ProcessDetail {
        id: id.to_owned(),
        title: row.0,
        description: row.1,
        steps,
        parent_id: if parent_visible { row.3 } else { None },
        position: row.4,
        version: row.5,
        created_by: if hide_authors { None } else { row.6 },
        updated_by: if hide_authors { None } else { row.7 },
        created_at: row.8,
        updated_at: row.9,
        areas,
        clients,
        tags,
        code_blocks,
        attachments,
        children,
        breadcrumbs,
        can_edit: can(p, Action::Update, &Resource::Process(info.clone())).is_ok(),
        can_delete: can(p, Action::Delete, &Resource::Process(info.clone())).is_ok(),
    })
}

// ───────────────────────── Handlers ─────────────────────────

/// Procesos visibles (lista plana con `parentId` y `position` para armar el árbol).
#[utoipa::path(
    get,
    path = "/processes",
    tag = "procesos",
    params(ListQuery),
    responses(
        (status = 200, body = ProcessList),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody)
    )
)]
async fn list_processes(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<ProcessList>> {
    can(&p, Action::Read, &process_kind(&p))?;
    let query = q.q.as_deref().map(str::trim).filter(|s| !s.is_empty());
    if query.is_some_and(|s| s.chars().count() > MAX_QUERY) {
        return Err(AppError::bad_request("q: demasiado largo"));
    }
    let pattern = query.map(|s| format!("%{}%", like_escape(s)));
    // Un CLIENT solo recibe de la BD los procesos compartidos con su cliente.
    let client_filter = if p.role == Role::Client {
        Some(p.client_id.clone().ok_or(AppError::Forbidden)?)
    } else {
        None
    };
    let mut conn = state.pool.acquire().await?;
    let rows: Vec<ProcRow> = sqlx::query_as(concat!(
        proc_select!(),
        " ($3::text IS NULL OR kimeku_unaccent(p.title) ILIKE kimeku_unaccent($3)) AS matches
          FROM processes p
          WHERE p.org_id = $1
            AND ($2::text IS NULL OR EXISTS (SELECT 1 FROM process_clients pc WHERE pc.process_id = p.id AND pc.client_id = $2))
          ORDER BY p.parent_id NULLS FIRST, p.position, p.created_at, p.id
          LIMIT $4"
    ))
    .bind(&p.org_id)
    .bind(&client_filter)
    .bind(&pattern)
    .bind(MAX_LIST as i64 + 1)
    .fetch_all(&mut *conn)
    .await?;
    let mut rows = rows;
    let truncated = rows.len() > MAX_LIST;
    rows.truncate(MAX_LIST);
    let visible: Vec<ProcRow> = rows.into_iter().filter(|r| r.readable(&p)).collect();
    let ids: HashSet<String> = visible.iter().map(|r| r.id.clone()).collect();
    let is_client = p.role == Role::Client;
    let items = visible
        .into_iter()
        .filter(|r| r.matches)
        .map(|r| ProcessListItem {
            parent_id: r.parent_id.filter(|pid| ids.contains(pid)),
            area_ids: if is_client { vec![] } else { r.area_ids },
            client_ids: if is_client {
                p.client_id.iter().cloned().collect()
            } else {
                r.client_ids
            },
            id: r.id,
            title: r.title,
            position: r.position,
            version: r.version,
            updated_at: r.updated_at,
            tag_ids: if is_client { vec![] } else { r.tag_ids },
        })
        .collect();
    Ok(Json(ProcessList { items, truncated }))
}

/// Detalle de un proceso visible.
#[utoipa::path(
    get,
    path = "/processes/{id}",
    tag = "procesos",
    params(("id" = String, Path)),
    responses(
        (status = 200, body = ProcessDetail),
        (status = 401, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn get_process(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<ProcessDetail>> {
    let mut conn = state.pool.acquire().await?;
    let info = visible_info(&mut conn, &p, &id).await?;
    Ok(Json(load_detail(&mut conn, &p, &id, &info).await?))
}

/// Crea un proceso (EDITOR+). Con `parentId`, el padre debe ser visible y editable.
#[utoipa::path(
    post,
    path = "/processes",
    tag = "procesos",
    request_body = CreateProcess,
    responses(
        (status = 201, body = ProcessDetail),
        (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody, description = "Padre inexistente o no visible")
    )
)]
async fn create_process(
    State(state): State<AppState>,
    Auth(p): Auth,
    ApiJson(body): ApiJson<CreateProcess>,
) -> AppResult<(StatusCode, Json<ProcessDetail>)> {
    can(&p, Action::Create, &process_kind(&p))?;
    let title = required_text(&body.title, "title", MAX_TITLE)?;
    let description = optional_text(body.description.as_deref(), "description", MAX_DESCRIPTION)?;
    steps::validate(&body.steps)?;
    let change = ContentChange {
        title: None,
        description: None,
        steps: Some(body.steps.clone()),
        area_ids: Some(id_list(&body.area_ids, "areaIds")?),
        client_ids: Some(id_list(&body.client_ids, "clientIds")?),
        tag_ids: Some(id_list(&body.tag_ids, "tagIds")?),
        code_blocks: Some(clean_blocks(&body.code_blocks)?),
        attach: id_list(&body.file_ids, "fileIds")?,
        detach: vec![],
    };

    let mut tx = state.pool.begin().await?;
    if let Some(pid) = &body.parent_id {
        let parent = visible_info(&mut tx, &p, pid).await?;
        can(&p, Action::Create, &Resource::Process(parent))?;
    }
    check_refs(&mut tx, &p.org_id, &change).await?;
    lock_tree(&mut tx, &p.org_id).await?;
    let id: String = sqlx::query_scalar(
        "INSERT INTO processes (org_id, title, description, parent_id, position, created_by, updated_by)
         VALUES ($1, $2, $3, $4,
                 (SELECT COALESCE(MAX(position) + 1, 0) FROM processes
                  WHERE org_id = $1 AND parent_id IS NOT DISTINCT FROM $4),
                 $5, $5)
         RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&title)
    .bind(&description)
    .bind(&body.parent_id)
    .bind(&p.user_id)
    .fetch_one(&mut *tx)
    .await?;
    apply_content(&mut tx, &p, &id, &change).await?;
    let (snap, _) = load_snapshot(&mut tx, &p.org_id, &id).await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(snap.to_value()),
            reason: None,
        },
    )
    .await?;
    let info = load_info(&mut tx, &p.org_id, &id)
        .await?
        .ok_or(AppError::NotFound)?;
    let detail = load_detail(&mut tx, &p, &id, &info).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(detail)))
}

/// Edita el contenido. Antes de cambiar, guarda la instantánea completa como versión.
#[utoipa::path(
    put,
    path = "/processes/{id}",
    tag = "procesos",
    params(("id" = String, Path)),
    request_body = UpdateProcess,
    responses(
        (status = 200, body = ProcessDetail),
        (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "La versión cambió (expectedVersion)")
    )
)]
async fn update_process(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<UpdateProcess>,
) -> AppResult<Json<ProcessDetail>> {
    let note = optional_text(body.note.as_deref(), "note", MAX_NOTE)?;
    if let Some(s) = &body.steps {
        steps::validate(s)?;
    }
    let change = ContentChange {
        title: body
            .title
            .as_deref()
            .map(|t| required_text(t, "title", MAX_TITLE))
            .transpose()?,
        description: body
            .description
            .as_deref()
            .map(|d| optional_text(Some(d), "description", MAX_DESCRIPTION))
            .transpose()?,
        steps: body.steps.clone(),
        area_ids: body
            .area_ids
            .as_deref()
            .map(|v| id_list(v, "areaIds"))
            .transpose()?,
        client_ids: body
            .client_ids
            .as_deref()
            .map(|v| id_list(v, "clientIds"))
            .transpose()?,
        tag_ids: body
            .tag_ids
            .as_deref()
            .map(|v| id_list(v, "tagIds"))
            .transpose()?,
        code_blocks: body.code_blocks.as_deref().map(clean_blocks).transpose()?,
        attach: id_list(&body.attach_file_ids, "attachFileIds")?,
        detach: id_list(&body.detach_file_ids, "detachFileIds")?,
    };

    preauthorize(&state, &p, &id, Action::Update).await?;
    let mut tx = state.pool.begin().await?;
    match update_in_tx(
        &mut tx,
        &p,
        &id,
        &change,
        body.expected_version,
        note.as_deref(),
    )
    .await
    {
        Ok(Some(detail)) => {
            tx.commit().await?;
            Ok(Json(detail))
        }
        Ok(None) => {
            // Nada cambió: sin versión nueva ni actividad.
            tx.rollback().await?;
            let mut conn = state.pool.acquire().await?;
            let info = visible_info(&mut conn, &p, &id).await?;
            Ok(Json(load_detail(&mut conn, &p, &id, &info).await?))
        }
        Err(e) => {
            if let Err(re) = tx.rollback().await {
                tracing::warn!(error = ?re, "no se pudo deshacer la transacción");
            }
            Err(e)
        }
    }
}

/// Cuerpo transaccional de la edición. `None` si el contenido no cambió (hay que deshacer).
async fn update_in_tx(
    tx: &mut PgConnection,
    p: &Principal,
    id: &str,
    change: &ContentChange,
    expected_version: Option<i32>,
    note: Option<&str>,
) -> Result<Option<ProcessDetail>, AppError> {
    lock_row(tx, &p.org_id, id).await?;
    let info = visible_info(tx, p, id).await?;
    can(p, Action::Update, &Resource::Process(info))?;
    let (before, version) = load_snapshot(tx, &p.org_id, id).await?;
    if expected_version.is_some_and(|v| v != version) {
        return Err(AppError::Conflict(format!(
            "el proceso cambió (versión actual {version}); recarga y vuelve a intentar"
        )));
    }
    check_refs(tx, &p.org_id, change).await?;
    apply_content(tx, p, id, change).await?;
    let (after, _) = load_snapshot(tx, &p.org_id, id).await?;
    if after.content_value() == before.content_value() {
        return Ok(None);
    }
    commit_version(tx, p, id, version, &before, &after, "updated", note, None).await?;
    // Se devuelve el detalle aunque el cambio (p. ej. de áreas) lo deje fuera de la
    // vista de quien edita: tenía permiso al hacerlo.
    let info = load_info(tx, &p.org_id, id)
        .await?
        .ok_or(AppError::NotFound)?;
    Ok(Some(load_detail(tx, p, id, &info).await?))
}

/// Mueve un proceso a otro padre y/o posición (trazado como `moved`).
#[utoipa::path(
    post,
    path = "/processes/{id}/move",
    tag = "procesos",
    params(("id" = String, Path)),
    request_body = MoveProcess,
    responses(
        (status = 200, body = MoveResult),
        (status = 400, body = ErrorBody, description = "Crearía un ciclo"),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn move_process(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    ApiJson(body): ApiJson<MoveProcess>,
) -> AppResult<Json<MoveResult>> {
    ensure_internal(&p)?;
    if body.parent_id.as_deref() == Some(id.as_str()) {
        return Err(map_cycle_msg());
    }
    preauthorize(&state, &p, &id, Action::Move).await?;
    let mut tx = state.pool.begin().await?;
    let r = move_in_tx(&mut tx, &p, id, body).await;
    Ok(Json(finish_tx(tx, r).await?))
}

async fn move_in_tx(
    tx: &mut PgConnection,
    p: &Principal,
    id: String,
    body: MoveProcess,
) -> Result<MoveResult, AppError> {
    lock_tree(tx, &p.org_id).await?;
    lock_row(tx, &p.org_id, &id).await?;
    let info = visible_info(tx, p, &id).await?;
    can(p, Action::Move, &Resource::Process(info))?;
    if let Some(pid) = &body.parent_id {
        let parent = visible_info(tx, p, pid).await?;
        can(p, Action::Create, &Resource::Process(parent))?;
    }
    let (old_parent, old_pos): (Option<String>, i32) =
        sqlx::query_as("SELECT parent_id, position FROM processes WHERE id = $1 AND org_id = $2")
            .bind(&id)
            .bind(&p.org_id)
            .fetch_one(&mut *tx)
            .await?;
    let old_siblings = children_ids(tx, &p.org_id, old_parent.as_deref()).await?;
    let same_parent = old_parent == body.parent_id;
    let mut new_siblings = if same_parent {
        old_siblings.clone()
    } else {
        children_ids(tx, &p.org_id, body.parent_id.as_deref()).await?
    };
    new_siblings.retain(|s| s != &id);
    let idx = body
        .position
        .map(|x| x.clamp(0, new_siblings.len() as i32) as usize)
        .unwrap_or(new_siblings.len());
    new_siblings.insert(idx, id.clone());
    let old_idx = old_siblings.iter().position(|s| s == &id).unwrap_or(0);
    if same_parent && old_idx == idx && old_pos == idx as i32 {
        return Ok(MoveResult {
            id,
            parent_id: body.parent_id,
            position: old_pos,
        });
    }
    if !same_parent {
        sqlx::query(
            "UPDATE processes SET parent_id = $3, updated_by = $4 WHERE id = $1 AND org_id = $2",
        )
        .bind(&id)
        .bind(&p.org_id)
        .bind(&body.parent_id)
        .bind(&p.user_id)
        .execute(&mut *tx)
        .await
        .map_err(map_cycle)?;
        let remaining: Vec<String> = old_siblings.into_iter().filter(|s| s != &id).collect();
        write_positions(tx, &p.org_id, &remaining).await?;
    }
    write_positions(tx, &p.org_id, &new_siblings).await?;
    activity::record(
        tx,
        p,
        Entry {
            entity_type: ENTITY,
            entity_id: &id,
            action: "moved",
            before: Some(json!({ "parentId": old_parent, "position": old_pos })),
            after: Some(json!({ "parentId": body.parent_id, "position": idx })),
            reason: None,
        },
    )
    .await?;
    Ok(MoveResult {
        id,
        parent_id: body.parent_id,
        position: idx as i32,
    })
}

fn map_cycle_msg() -> AppError {
    AppError::bad_request(
        "movimiento no válido: crearía un ciclo en la jerarquía (un proceso no puede quedar dentro de sí mismo o de un descendiente)",
    )
}

/// Reordena hijos de un padre (trazado como `reordered`).
#[utoipa::path(
    post,
    path = "/processes/reorder",
    tag = "procesos",
    request_body = ReorderProcesses,
    responses(
        (status = 200, body = ReorderResult),
        (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn reorder_processes(
    State(state): State<AppState>,
    Auth(p): Auth,
    ApiJson(body): ApiJson<ReorderProcesses>,
) -> AppResult<Json<ReorderResult>> {
    ensure_internal(&p)?;
    if body.ordered_ids.is_empty() || body.ordered_ids.len() > MAX_REORDER {
        return Err(AppError::bad_request(format!(
            "orderedIds: entre 1 y {MAX_REORDER} elementos"
        )));
    }
    let unique: HashSet<&String> = body.ordered_ids.iter().collect();
    if unique.len() != body.ordered_ids.len()
        || body.ordered_ids.iter().any(|i| i.len() > MAX_ID_LEN)
    {
        return Err(AppError::bad_request(
            "orderedIds: ids repetidos o no válidos",
        ));
    }
    let mut tx = state.pool.begin().await?;
    lock_tree(&mut tx, &p.org_id).await?;
    if let Some(pid) = &body.parent_id {
        let parent = visible_info(&mut tx, &p, pid).await?;
        can(&p, Action::Create, &Resource::Process(parent))?;
    }
    let children = children_ids(&mut tx, &p.org_id, body.parent_id.as_deref()).await?;
    let child_set: HashSet<&String> = children.iter().collect();
    let not_children =
        || AppError::bad_request("orderedIds: uno o más procesos no son hijos de ese padre");
    if body.ordered_ids.iter().any(|i| !child_set.contains(i)) {
        return Err(not_children());
    }
    for cid in &body.ordered_ids {
        let info = load_info(&mut tx, &p.org_id, cid)
            .await?
            .ok_or_else(not_children)?;
        let res = Resource::Process(info);
        // No visible → mismo error que "no es hijo" (no revelar que existe).
        can(&p, Action::Read, &res).map_err(|_| not_children())?;
        can(&p, Action::Move, &res)?;
    }
    let mut next = body.ordered_ids.iter();
    let new_order: Vec<String> = children
        .iter()
        .map(|c| {
            if unique.contains(c) {
                next.next().cloned().unwrap_or_else(|| c.clone())
            } else {
                c.clone()
            }
        })
        .collect();
    let old_pos: HashMap<String, i32> = sqlx::query_as::<_, (String, i32)>(
        "SELECT id, position FROM processes WHERE org_id = $1 AND id = ANY($2)",
    )
    .bind(&p.org_id)
    .bind(&body.ordered_ids)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let before_listed: Vec<&String> = children.iter().filter(|c| unique.contains(c)).collect();
    let items: Vec<MoveResult> = body
        .ordered_ids
        .iter()
        .map(|i| MoveResult {
            id: i.clone(),
            parent_id: body.parent_id.clone(),
            position: new_order.iter().position(|x| x == i).unwrap_or(0) as i32,
        })
        .collect();
    let changed = items
        .iter()
        .any(|it| old_pos.get(&it.id).copied() != Some(it.position));
    if !changed {
        tx.rollback().await?;
        return Ok(Json(ReorderResult {
            parent_id: body.parent_id,
            items,
        }));
    }
    write_positions(&mut tx, &p.org_id, &new_order).await?;
    let (entity_type, entity_id) = match &body.parent_id {
        Some(pid) => (ENTITY, pid.clone()),
        None => (ROOT_ENTITY, p.org_id.clone()),
    };
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type,
            entity_id: &entity_id,
            action: "reordered",
            before: Some(json!({ "parentId": body.parent_id, "order": before_listed })),
            after: Some(json!({ "parentId": body.parent_id, "order": body.ordered_ids })),
            reason: None,
        },
    )
    .await?;
    // Además, una entrada por cada proceso cuya posición cambió (su propia línea de tiempo).
    for it in &items {
        let old = old_pos.get(&it.id).copied();
        if old != Some(it.position) {
            activity::record(
                &mut tx,
                &p,
                Entry {
                    entity_type: ENTITY,
                    entity_id: &it.id,
                    action: "reordered",
                    before: Some(json!({ "parentId": body.parent_id, "position": old })),
                    after: Some(json!({ "parentId": body.parent_id, "position": it.position })),
                    reason: None,
                },
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(Json(ReorderResult {
        parent_id: body.parent_id,
        items,
    }))
}

/// Borra un proceso y su subárbol (solo ADMIN). Cada proceso borrado queda en la
/// línea de tiempo con su instantánea completa.
#[utoipa::path(
    delete,
    path = "/processes/{id}",
    tag = "procesos",
    params(("id" = String, Path)),
    responses(
        (status = 204),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody),
        (status = 409, body = ErrorBody, description = "Tiene ejecuciones (historial) asociadas")
    )
)]
async fn delete_process(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    preauthorize(&state, &p, &id, Action::Delete).await?;
    let mut tx = state.pool.begin().await?;
    let r = delete_in_tx(&mut tx, &p, &id).await;
    finish_tx(tx, r).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn delete_in_tx(tx: &mut PgConnection, p: &Principal, id: &str) -> Result<(), AppError> {
    lock_tree(tx, &p.org_id).await?;
    lock_row(tx, &p.org_id, id).await?;
    let info = visible_info(tx, p, id).await?;
    can(p, Action::Delete, &Resource::Process(info))?;
    let ids = subtree_ids(tx, &p.org_id, id).await?;
    let mut parent_of_root = None;
    for pid in &ids {
        let (snap, version) = load_snapshot(tx, &p.org_id, pid).await?;
        let reason = (pid != id).then(|| format!("eliminado junto con su ancestro {id}"));
        let mut before = snap.to_value();
        before["version"] = json!(version);
        if pid == id {
            parent_of_root = snap.parent_id.clone();
        }
        activity::record(
            tx,
            p,
            Entry {
                entity_type: ENTITY,
                entity_id: pid,
                action: "deleted",
                before: Some(before),
                after: None,
                reason: reason.as_deref(),
            },
        )
        .await?;
    }
    // Los archivos adjuntos se borran (el GC elimina su contenido).
    sqlx::query(
        "DELETE FROM files WHERE org_id = $2 AND id IN (SELECT file_id FROM attachments WHERE process_id = ANY($1))",
    )
    .bind(&ids)
    .bind(&p.org_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM processes WHERE id = $1 AND org_id = $2")
        .bind(id)
        .bind(&p.org_id)
        .execute(&mut *tx)
        .await
        .map_err(|e| match AppError::from(e) {
            AppError::Conflict(_) => AppError::Conflict(
                "no se puede borrar: el proceso (o un descendiente) tiene ejecuciones u otros datos asociados".into(),
            ),
            other => other,
        })?;
    let siblings = children_ids(tx, &p.org_id, parent_of_root.as_deref()).await?;
    write_positions(tx, &p.org_id, &siblings).await?;
    Ok(())
}

/// Versiones anteriores de un proceso (usuarios internos).
#[utoipa::path(
    get,
    path = "/processes/{id}/versions",
    tag = "procesos",
    params(("id" = String, Path)),
    responses(
        (status = 200, body = VersionList),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn list_versions(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<VersionList>> {
    let mut conn = state.pool.acquire().await?;
    let info = visible_info(&mut conn, &p, &id).await?;
    ensure_internal(&p)?;
    let current_version: i32 =
        sqlx::query_scalar("SELECT version FROM processes WHERE id = $1 AND org_id = $2")
            .bind(&id)
            .bind(&p.org_id)
            .fetch_one(&mut *conn)
            .await?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        i32,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        Vec<String>,
    )> = sqlx::query_as(concat!(
        "SELECT v.version, v.note, v.edited_by, u.name AS edited_by_name, ",
        rfc3339!("v.created_at"),
        " AS created_at,
         CASE WHEN jsonb_typeof(v.data->'areaIds') = 'array'
              THEN ARRAY(SELECT jsonb_array_elements_text(v.data->'areaIds'))
              ELSE '{}'::text[] END AS area_ids
         FROM process_versions v LEFT JOIN users u ON u.id = v.edited_by AND u.org_id = $2
         WHERE v.process_id = $1 ORDER BY v.version DESC LIMIT 1000"
    ))
    .bind(&id)
    .bind(&p.org_id)
    .fetch_all(&mut *conn)
    .await?;
    // Solo las versiones que también serían visibles con las áreas que tenían entonces.
    let items = rows
        .into_iter()
        .filter(|r| snapshot_readable(&p, &info, &r.5))
        .map(
            |(version, note, edited_by, edited_by_name, created_at, _)| VersionSummary {
                version,
                note,
                edited_by,
                edited_by_name,
                created_at,
            },
        )
        .collect();
    Ok(Json(VersionList {
        current_version,
        items,
    }))
}

/// Resuelve la instantánea de la versión `v` (la vigente o una guardada). `info` = datos de
/// pertenencia actuales (ya autorizados): una versión guardada exige además que `p` pudiera
/// verla con las áreas de su instantánea (404 si no).
async fn resolve_version(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
    v: i32,
    info: &ProcessInfo,
) -> Result<VersionDetail, AppError> {
    let (snap, current) = load_snapshot(conn, &p.org_id, id).await?;
    if v == current {
        return Ok(VersionDetail {
            version: v,
            current: true,
            note: None,
            edited_by: None,
            created_at: None,
            data: snap,
        });
    }
    let row: (serde_json::Value, Option<String>, Option<String>, String) = sqlx::query_as(concat!(
        "SELECT data, note, edited_by, ",
        rfc3339!("created_at"),
        " FROM process_versions WHERE process_id = $1 AND version = $2"
    ))
    .bind(id)
    .bind(v)
    .fetch_optional(&mut *conn)
    .await?
    .ok_or(AppError::NotFound)?;
    let data: ProcessSnapshot = serde_json::from_value(row.0)
        .map_err(|e| AppError::Internal(anyhow::anyhow!("instantánea ilegible: {e}")))?;
    if !snapshot_readable(p, info, &data.area_ids) {
        return Err(AppError::NotFound);
    }
    Ok(VersionDetail {
        version: v,
        current: false,
        note: row.1,
        edited_by: row.2,
        created_at: Some(row.3),
        data,
    })
}

/// Una versión (instantánea completa). `v` puede ser la versión vigente.
#[utoipa::path(
    get,
    path = "/processes/{id}/versions/{v}",
    tag = "procesos",
    params(("id" = String, Path), ("v" = i32, Path)),
    responses(
        (status = 200, body = VersionDetail),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn get_version(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, v)): Path<(String, i32)>,
) -> AppResult<Json<VersionDetail>> {
    let mut conn = state.pool.acquire().await?;
    let info = visible_info(&mut conn, &p, &id).await?;
    ensure_internal(&p)?;
    Ok(Json(resolve_version(&mut conn, &p, &id, v, &info).await?))
}

/// Diferencias por campo entre dos versiones (diff por líneas en los textos).
#[utoipa::path(
    get,
    path = "/processes/{id}/versions/{a}/diff/{b}",
    tag = "procesos",
    params(("id" = String, Path), ("a" = i32, Path), ("b" = i32, Path)),
    responses(
        (status = 200, body = VersionDiff),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn diff_versions(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, a, b)): Path<(String, i32, i32)>,
) -> AppResult<Json<VersionDiff>> {
    let mut conn = state.pool.acquire().await?;
    let info = visible_info(&mut conn, &p, &id).await?;
    ensure_internal(&p)?;
    let va = resolve_version(&mut conn, &p, &id, a, &info).await?;
    let vb = resolve_version(&mut conn, &p, &id, b, &info).await?;
    Ok(Json(VersionDiff {
        from: a,
        to: b,
        changes: field_diff(&va.data.to_value(), &vb.data.to_value()),
    }))
}

/// Restaura el contenido de una versión anterior como una versión nueva (`restored`).
/// No cambia la jerarquía ni el orden, ni recupera adjuntos ya quitados.
#[utoipa::path(
    post,
    path = "/processes/{id}/versions/{v}/restore",
    tag = "procesos",
    params(("id" = String, Path), ("v" = i32, Path)),
    responses(
        (status = 200, body = ProcessDetail),
        (status = 400, body = ErrorBody),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn restore_version(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, v)): Path<(String, i32)>,
) -> AppResult<Json<ProcessDetail>> {
    ensure_internal(&p)?;
    preauthorize(&state, &p, &id, Action::Update).await?;
    let mut tx = state.pool.begin().await?;
    let r = restore_in_tx(&mut tx, &p, &id, v).await;
    Ok(Json(finish_tx(tx, r).await?))
}

async fn restore_in_tx(
    tx: &mut PgConnection,
    p: &Principal,
    id: &str,
    v: i32,
) -> Result<ProcessDetail, AppError> {
    lock_row(tx, &p.org_id, id).await?;
    let info = visible_info(tx, p, id).await?;
    can(p, Action::Update, &Resource::Process(info.clone()))?;
    let target = resolve_version(tx, p, id, v, &info).await?;
    if target.current {
        return Err(AppError::bad_request("esa es la versión vigente"));
    }
    let (before, version) = load_snapshot(tx, &p.org_id, id).await?;
    let old = target.data;
    // Solo referencias que siguen existiendo en la organización.
    let area_ids = filter_in_org(tx, &p.org_id, OrgTable::Areas, &old.area_ids).await?;
    let client_ids = filter_in_org(tx, &p.org_id, OrgTable::Clients, &old.client_ids).await?;
    let tag_ids = filter_in_org(tx, &p.org_id, OrgTable::Tags, &old.tag_ids).await?;
    let users: HashSet<String> = filter_in_org(
        tx,
        &p.org_id,
        OrgTable::InternalUsers,
        &steps::responsible_user_ids(&old.steps),
    )
    .await?
    .into_iter()
    .collect();
    let mut restored_steps = old.steps.clone();
    for s in &mut restored_steps {
        if s.responsible_user_id
            .as_ref()
            .is_some_and(|u| !users.contains(u))
        {
            s.responsible_user_id = None;
        }
    }
    let current_block_ids: HashSet<String> =
        before.code_blocks.iter().map(|b| b.id.clone()).collect();
    let blocks: Vec<CodeBlockInput> = old
        .code_blocks
        .iter()
        .map(|b: &CodeBlockSnapshot| CodeBlockInput {
            id: current_block_ids.contains(&b.id).then(|| b.id.clone()),
            language: if b.language.trim().is_empty() {
                "text".into()
            } else {
                b.language.clone()
            },
            path: b.path.clone(),
            code: b.code.clone(),
            description: b.description.clone(),
            position: Some(b.position),
        })
        .collect();
    let change = ContentChange {
        title: Some(required_text(&old.title, "title", MAX_TITLE)?),
        description: Some(optional_text(
            old.description.as_deref(),
            "description",
            MAX_DESCRIPTION,
        )?),
        steps: Some(restored_steps),
        area_ids: Some(area_ids),
        client_ids: Some(client_ids),
        tag_ids: Some(tag_ids),
        code_blocks: Some(clean_blocks(&blocks)?),
        attach: vec![],
        detach: vec![],
    };
    apply_content(tx, p, id, &change).await?;
    let (after, _) = load_snapshot(tx, &p.org_id, id).await?;
    let note = format!("restaurada la versión {v}");
    commit_version(
        tx,
        p,
        id,
        version,
        &before,
        &after,
        "restored",
        Some(&note),
        Some(json!({ "restoredFrom": v })),
    )
    .await?;
    let info = load_info(tx, &p.org_id, id)
        .await?
        .ok_or(AppError::NotFound)?;
    load_detail(tx, p, id, &info).await
}

/// Línea de tiempo del proceso (y opcionalmente de sus descendientes visibles).
#[utoipa::path(
    get,
    path = "/processes/{id}/activity",
    tag = "procesos",
    params(("id" = String, Path), TimelineQuery),
    responses(
        (status = 200, body = ActivityPage),
        (status = 401, body = ErrorBody),
        (status = 403, body = ErrorBody),
        (status = 404, body = ErrorBody)
    )
)]
async fn process_activity(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Query(q): Query<TimelineQuery>,
) -> AppResult<Json<ActivityPage>> {
    let mut conn = state.pool.acquire().await?;
    let info = visible_info(&mut conn, &p, &id).await?;
    ensure_internal(&p)?;
    let ids = if q.include_children {
        // Una sola consulta (subárbol con datos de pertenencia, los más cercanos primero y
        // como mucho MAX_TIMELINE_PROCESSES) y filtro de visibilidad en memoria.
        #[allow(clippy::type_complexity)]
        let rows: Vec<(String, Option<String>, Vec<String>, Vec<String>)> = sqlx::query_as(
            "WITH RECURSIVE t(id, depth) AS (
                 SELECT id, 0 FROM processes WHERE id = $1 AND org_id = $2
                 UNION ALL
                 SELECT p.id, t.depth + 1 FROM processes p JOIN t ON p.parent_id = t.id
                 WHERE p.org_id = $2 AND t.depth < 1000
             )
             SELECT p.id, p.created_by,
                    COALESCE((SELECT array_agg(area_id ORDER BY area_id) FROM process_areas WHERE process_id = p.id), '{}'),
                    COALESCE((SELECT array_agg(client_id ORDER BY client_id) FROM process_clients WHERE process_id = p.id), '{}')
             FROM t JOIN processes p ON p.id = t.id
             ORDER BY t.depth, p.id
             LIMIT $3",
        )
        .bind(&id)
        .bind(&p.org_id)
        .bind(MAX_TIMELINE_PROCESSES as i64)
        .fetch_all(&mut *conn)
        .await?;
        rows.into_iter()
            .filter(|(pid, created_by, area_ids, client_ids)| {
                *pid == id
                    || can(
                        &p,
                        Action::Read,
                        &Resource::Process(ProcessInfo {
                            org_id: p.org_id.clone(),
                            created_by: created_by.clone(),
                            area_ids: area_ids.clone(),
                            client_ids: client_ids.clone(),
                        }),
                    )
                    .is_ok()
            })
            .map(|(pid, ..)| pid)
            .collect()
    } else {
        vec![id.clone()]
    };
    let mut page = crate::routes::activity::fetch(
        &mut conn,
        Filter {
            org_id: &p.org_id,
            entity_type: Some(ENTITY),
            entity_ids: Some(&ids),
            cursor: q.cursor,
            limit: clamp_limit(q.limit),
            ..Default::default()
        },
    )
    .await?;
    // Las entradas registran las áreas del momento: si con ellas `p` no habría podido ver el
    // proceso, se ocultan los datos (antes/después y motivo) y queda solo el hecho.
    for item in &mut page.items {
        let hidden = [item.before.as_ref(), item.after.as_ref()]
            .into_iter()
            .filter_map(logged_area_ids)
            .any(|areas| !snapshot_readable(&p, &info, &areas));
        if hidden {
            item.before = None;
            item.after = None;
            item.reason = None;
        }
    }
    Ok(Json(page))
}
