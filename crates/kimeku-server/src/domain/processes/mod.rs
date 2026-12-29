//! Dominio de procesos y catálogos: carga de datos de pertenencia, instantáneas para
//! versiones, validación de entradas y utilidades comunes de las rutas
//! (`processes`, `areas`, `clients`, `tags`, `org_nodes`, `activity`).

pub mod diff;
pub mod steps;

use axum::extract::{FromRequest, Request};
use kimeku_authz::{Action, Principal, ProcessInfo, Resource, can};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::ToSchema;

use crate::AppError;
use steps::ProcessStep;

/// Expresión SQL que formatea una columna `timestamptz` como RFC 3339 en UTC
/// (sqlx no tiene soporte para `jiff`; así evitamos otra dependencia de fechas).
macro_rules! rfc3339 {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            " AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')"
        )
    };
}
pub(crate) use rfc3339;

// ───────────────────────── Extractor JSON (errores → 400) ─────────────────────────

/// Igual que `axum::Json`, pero cualquier error de formato responde 400 con un mensaje
/// claro (axum responde 422/415 por defecto).
pub struct ApiJson<T>(pub T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    T: DeserializeOwned,
    S: Send + Sync,
{
    type Rejection = AppError;

    async fn from_request(req: Request, state: &S) -> Result<Self, Self::Rejection> {
        match axum::Json::<T>::from_request(req, state).await {
            Ok(axum::Json(v)) => Ok(ApiJson(v)),
            Err(e) => Err(AppError::bad_request(format!(
                "cuerpo JSON no válido: {}",
                e.body_text()
            ))),
        }
    }
}

// ───────────────────────── Paginación ─────────────────────────

pub const DEFAULT_LIMIT: i64 = 50;
pub const MAX_LIMIT: i64 = 200;

pub fn clamp_limit(limit: Option<i64>) -> i64 {
    limit.unwrap_or(DEFAULT_LIMIT).clamp(1, MAX_LIMIT)
}

// ───────────────────────── Validación de texto ─────────────────────────

pub const MAX_ID_LEN: usize = 100;
pub const MAX_IDS: usize = 100;

/// Texto obligatorio: se recorta; vacío o más largo que `max` → 400.
pub fn required_text(value: &str, field: &str, max: usize) -> Result<String, AppError> {
    let v = value.trim();
    if v.is_empty() {
        return Err(AppError::bad_request(format!("{field}: es obligatorio")));
    }
    if v.chars().count() > max {
        return Err(AppError::bad_request(format!(
            "{field}: máximo {max} caracteres"
        )));
    }
    Ok(v.to_owned())
}

/// Texto opcional: se recorta; vacío → `None`; más largo que `max` → 400.
pub fn optional_text(
    value: Option<&str>,
    field: &str,
    max: usize,
) -> Result<Option<String>, AppError> {
    match value.map(str::trim) {
        None | Some("") => Ok(None),
        Some(v) if v.chars().count() > max => Err(AppError::bad_request(format!(
            "{field}: máximo {max} caracteres"
        ))),
        Some(v) => Ok(Some(v.to_owned())),
    }
}

/// Lista de ids: sin repetidos, ordenada, con límite de cantidad y longitud.
pub fn id_list(ids: &[String], field: &str) -> Result<Vec<String>, AppError> {
    if ids.len() > MAX_IDS {
        return Err(AppError::bad_request(format!(
            "{field}: máximo {MAX_IDS} elementos"
        )));
    }
    if ids.iter().any(|i| i.is_empty() || i.len() > MAX_ID_LEN) {
        return Err(AppError::bad_request(format!("{field}: id no válido")));
    }
    let mut v = ids.to_vec();
    v.sort();
    v.dedup();
    Ok(v)
}

/// Tablas de catálogo con `org_id` (lista fija: nunca viene de la entrada del usuario).
#[derive(Debug, Clone, Copy)]
pub enum OrgTable {
    Areas,
    Clients,
    Tags,
    InternalUsers,
}

/// Comprueba que todos los `ids` existen en la organización (400 si no).
pub async fn ensure_in_org(
    conn: &mut PgConnection,
    org_id: &str,
    table: OrgTable,
    ids: &[String],
    field: &str,
) -> Result<(), AppError> {
    if ids.is_empty() {
        return Ok(());
    }
    let sql = match table {
        OrgTable::Areas => "SELECT count(*) FROM areas WHERE org_id = $1 AND id = ANY($2)",
        OrgTable::Clients => "SELECT count(*) FROM clients WHERE org_id = $1 AND id = ANY($2)",
        OrgTable::Tags => "SELECT count(*) FROM tags WHERE org_id = $1 AND id = ANY($2)",
        OrgTable::InternalUsers => {
            "SELECT count(*) FROM users WHERE org_id = $1 AND id = ANY($2) AND role <> 'CLIENT'"
        }
    };
    let n: i64 = sqlx::query_scalar(sql)
        .bind(org_id)
        .bind(ids)
        .fetch_one(&mut *conn)
        .await?;
    if n as usize != ids.len() {
        return Err(AppError::bad_request(format!(
            "{field}: uno o más ids no existen"
        )));
    }
    Ok(())
}

/// Devuelve, ordenados, los `ids` que existen en la organización (descarta el resto).
pub async fn filter_in_org(
    conn: &mut PgConnection,
    org_id: &str,
    table: OrgTable,
    ids: &[String],
) -> Result<Vec<String>, AppError> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    let sql = match table {
        OrgTable::Areas => "SELECT id FROM areas WHERE org_id = $1 AND id = ANY($2) ORDER BY id",
        OrgTable::Clients => {
            "SELECT id FROM clients WHERE org_id = $1 AND id = ANY($2) ORDER BY id"
        }
        OrgTable::Tags => "SELECT id FROM tags WHERE org_id = $1 AND id = ANY($2) ORDER BY id",
        OrgTable::InternalUsers => {
            "SELECT id FROM users WHERE org_id = $1 AND id = ANY($2) AND role <> 'CLIENT' ORDER BY id"
        }
    };
    Ok(sqlx::query_scalar(sql)
        .bind(org_id)
        .bind(ids)
        .fetch_all(&mut *conn)
        .await?)
}

// ───────────────────────── Pertenencia ─────────────────────────

#[derive(sqlx::FromRow)]
struct InfoRow {
    org_id: String,
    created_by: Option<String>,
    area_ids: Vec<String>,
    client_ids: Vec<String>,
}

/// Carga los datos de pertenencia de un proceso **de la organización** `org_id`.
pub async fn load_info(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
) -> Result<Option<ProcessInfo>, AppError> {
    if id.is_empty() || id.len() > MAX_ID_LEN {
        return Ok(None);
    }
    let row: Option<InfoRow> = sqlx::query_as(
        "SELECT p.org_id, p.created_by,
                COALESCE((SELECT array_agg(area_id ORDER BY area_id) FROM process_areas WHERE process_id = p.id), '{}') AS area_ids,
                COALESCE((SELECT array_agg(client_id ORDER BY client_id) FROM process_clients WHERE process_id = p.id), '{}') AS client_ids
         FROM processes p WHERE p.id = $1 AND p.org_id = $2",
    )
    .bind(id)
    .bind(org_id)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(row.map(|r| ProcessInfo {
        org_id: r.org_id,
        created_by: r.created_by,
        area_ids: r.area_ids,
        client_ids: r.client_ids,
    }))
}

/// Carga un proceso y exige que sea visible (404 si no existe o no es visible).
pub async fn visible_info(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
) -> Result<ProcessInfo, AppError> {
    let info = load_info(conn, &p.org_id, id)
        .await?
        .ok_or(AppError::NotFound)?;
    can(p, Action::Read, &Resource::Process(info.clone())).map_err(|_| AppError::NotFound)?;
    Ok(info)
}

/// Bloquea (hasta el fin de la transacción) la jerarquía de procesos de la organización,
/// para que crear/mover/reordenar/borrar no se pisen ni formen ciclos por concurrencia.
pub async fn lock_tree(conn: &mut PgConnection, org_id: &str) -> Result<(), AppError> {
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('kimeku:process-tree:' || $1, 0))")
        .bind(org_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Hijos de `parent_id` en orden actual.
pub async fn children_ids(
    conn: &mut PgConnection,
    org_id: &str,
    parent_id: Option<&str>,
) -> Result<Vec<String>, AppError> {
    Ok(sqlx::query_scalar(
        "SELECT id FROM processes WHERE org_id = $1 AND parent_id IS NOT DISTINCT FROM $2
         ORDER BY position, created_at, id",
    )
    .bind(org_id)
    .bind(parent_id)
    .fetch_all(&mut *conn)
    .await?)
}

/// Reescribe las posiciones `0..n` según `ordered` (solo las que cambian).
pub async fn write_positions(
    conn: &mut PgConnection,
    org_id: &str,
    ordered: &[String],
) -> Result<(), AppError> {
    let positions: Vec<i32> = (0..ordered.len() as i32).collect();
    sqlx::query(
        "UPDATE processes p SET position = v.pos
         FROM unnest($1::text[], $2::int4[]) AS v(id, pos)
         WHERE p.id = v.id AND p.org_id = $3 AND p.position <> v.pos",
    )
    .bind(ordered)
    .bind(&positions)
    .bind(org_id)
    .execute(&mut *conn)
    .await?;
    Ok(())
}

/// Convierte un error de BD de una actualización de jerarquía en un 400 claro si es un ciclo.
pub fn map_cycle(e: sqlx::Error) -> AppError {
    if let sqlx::Error::Database(db) = &e
        && db.code().as_deref() == Some("23514")
    {
        return AppError::bad_request(
            "movimiento no válido: crearía un ciclo en la jerarquía (un proceso no puede quedar dentro de sí mismo o de un descendiente)",
        );
    }
    e.into()
}

// ───────────────────────── Instantáneas (versiones) ─────────────────────────

/// Bloque de código tal como queda en una instantánea.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase", default)]
pub struct CodeBlockSnapshot {
    pub id: String,
    pub language: String,
    pub path: Option<String>,
    pub code: String,
    pub description: Option<String>,
    pub position: i32,
}

/// Estado completo de un proceso (contenido + jerarquía + relaciones).
/// Es lo que se guarda en `process_versions.data` y en `activity_log` al borrar.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct ProcessSnapshot {
    pub title: String,
    pub description: Option<String>,
    pub steps: Vec<ProcessStep>,
    pub parent_id: Option<String>,
    pub position: i32,
    pub area_ids: Vec<String>,
    pub client_ids: Vec<String>,
    pub tag_ids: Vec<String>,
    pub code_blocks: Vec<CodeBlockSnapshot>,
    pub attachment_file_ids: Vec<String>,
}

impl ProcessSnapshot {
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Solo el contenido versionado (sin jerarquía ni orden, que se trazan con `moved`/`reordered`).
    pub fn content_value(&self) -> serde_json::Value {
        let mut v = self.to_value();
        if let Some(m) = v.as_object_mut() {
            m.remove("parentId");
            m.remove("position");
        }
        v
    }
}

/// Lee la instantánea actual de un proceso (de la organización `org_id`).
pub async fn load_snapshot(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
) -> Result<(ProcessSnapshot, i32), AppError> {
    #[allow(clippy::type_complexity)]
    let row: (
        String,
        Option<String>,
        serde_json::Value,
        Option<String>,
        i32,
        i32,
        Vec<String>,
        Vec<String>,
        Vec<String>,
        Vec<String>,
    ) = sqlx::query_as(
        "SELECT p.title, p.description, p.steps, p.parent_id, p.position, p.version,
                COALESCE((SELECT array_agg(area_id ORDER BY area_id) FROM process_areas WHERE process_id = p.id), '{}'),
                COALESCE((SELECT array_agg(client_id ORDER BY client_id) FROM process_clients WHERE process_id = p.id), '{}'),
                COALESCE((SELECT array_agg(tag_id ORDER BY tag_id) FROM process_tags WHERE process_id = p.id), '{}'),
                COALESCE((SELECT array_agg(file_id ORDER BY created_at, file_id) FROM attachments WHERE process_id = p.id), '{}')
         FROM processes p WHERE p.id = $1 AND p.org_id = $2",
    )
    .bind(id)
    .bind(org_id)
    .fetch_one(&mut *conn)
    .await?;
    let steps: Vec<ProcessStep> = serde_json::from_value(row.2).unwrap_or_default();
    let code_blocks: Vec<CodeBlockSnapshot> = sqlx::query_as(
        "SELECT id, language, path, cached_code AS code, description, position
         FROM process_code_blocks WHERE process_id = $1 ORDER BY position, id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await?;
    Ok((
        ProcessSnapshot {
            title: row.0,
            description: row.1,
            steps,
            parent_id: row.3,
            position: row.4,
            area_ids: row.6,
            client_ids: row.7,
            tag_ids: row.8,
            attachment_file_ids: row.9,
            code_blocks,
        },
        row.5,
    ))
}

/// Ids del subárbol de `id` (incluido), de la organización.
pub async fn subtree_ids(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
) -> Result<Vec<String>, AppError> {
    Ok(sqlx::query_scalar(
        "WITH RECURSIVE t(id, depth) AS (
             SELECT id, 0 FROM processes WHERE id = $1 AND org_id = $2
             UNION ALL
             SELECT p.id, t.depth + 1 FROM processes p JOIN t ON p.parent_id = t.id
             WHERE p.org_id = $2 AND t.depth < 1000
         ) SELECT id FROM t ORDER BY depth DESC, id",
    )
    .bind(id)
    .bind(org_id)
    .fetch_all(&mut *conn)
    .await?)
}
