//! Bitácora: registros internos (no visibles para `CLIENT`) vinculados a procesos.
//!
//! - Ver: usuarios internos que ven **todos** los procesos vinculados.
//! - Crear: EDITOR+ (los procesos vinculados deben ser visibles para quien crea).
//! - Editar: el autor (EDITOR+) o un ADMIN. Antes de cada cambio se guarda una
//!   instantánea completa en `bitacora_versions`.
//! - Restaurar una versión: como editar (crea una versión nueva; ver [`restore_version`]).
//! - Borrar: ADMIN.
//!
//! Cada cambio queda en `activity_log` en la misma transacción.

use std::collections::HashMap;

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
use crate::domain::processes::diff::field_diff;
use crate::routes::processes::VersionDiff;
use crate::{AppError, AppResult, AppState};

pub const MAX_TITLE: usize = 200;
pub const MAX_DESCRIPTION: usize = 100_000;
pub const MAX_NOTE: usize = 1_000;
pub const MAX_PROCESSES: usize = 50;
const MAX_ID: usize = 64;

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_bitacoras, create_bitacora))
        .routes(routes!(get_bitacora, update_bitacora, delete_bitacora))
        .routes(routes!(list_versions))
        .routes(routes!(get_version))
        .routes(routes!(diff_bitacora_versions))
        .routes(routes!(restore_bitacora_version))
        .routes(routes!(bitacora_activity))
}

// ───────────────────────── Utilidades compartidas ─────────────────────────

/// `can(Read)` o 404 (no revelar que existe).
pub(crate) fn require_read(p: &Principal, res: &Resource) -> AppResult<()> {
    can(p, Action::Read, res).map_err(|_| AppError::NotFound)
}

/// Título obligatorio (recortado), 1..=200 caracteres.
pub(crate) fn validate_title(t: &str) -> AppResult<String> {
    let t = t.trim();
    if t.is_empty() {
        return Err(AppError::bad_request("el título es obligatorio"));
    }
    if t.chars().count() > MAX_TITLE {
        return Err(AppError::bad_request(format!(
            "el título admite como máximo {MAX_TITLE} caracteres"
        )));
    }
    Ok(t.to_owned())
}

/// Texto opcional con longitud máxima; vacío → `None`.
pub(crate) fn validate_text(t: Option<&str>, max: usize, what: &str) -> AppResult<Option<String>> {
    let Some(t) = t.map(str::trim).filter(|t| !t.is_empty()) else {
        return Ok(None);
    };
    if t.chars().count() > max {
        return Err(AppError::bad_request(format!(
            "{what} admite como máximo {max} caracteres"
        )));
    }
    Ok(Some(t.to_owned()))
}

/// Lista de ids: sin duplicados, longitud razonable, como máximo `max`.
pub(crate) fn validate_ids(ids: &[String], max: usize, what: &str) -> AppResult<Vec<String>> {
    if ids.len() > max {
        return Err(AppError::bad_request(format!(
            "demasiados {what} (máximo {max})"
        )));
    }
    let mut out: Vec<String> = Vec::with_capacity(ids.len());
    for id in ids {
        if id.is_empty() || id.len() > MAX_ID {
            return Err(AppError::bad_request(format!("id de {what} no válido")));
        }
        if !out.contains(id) {
            out.push(id.clone());
        }
    }
    Ok(out)
}

/// Página: límite por defecto 50, máximo 200.
pub(crate) fn page_limit(l: Option<i64>) -> i64 {
    l.unwrap_or(50).clamp(1, 200)
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct LinkedProcess {
    pub id: String,
    pub title: String,
}

/// Comprueba que todos los procesos existen en la organización y son visibles para `p`.
async fn visible_processes(
    conn: &mut PgConnection,
    p: &Principal,
    ids: &[String],
) -> AppResult<Vec<kimeku_authz::ProcessInfo>> {
    let infos = ownership::process_infos(conn, &p.org_id, ids).await?;
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        match infos.get(id) {
            Some(info) if can(p, Action::Read, &Resource::Process(info.clone())).is_ok() => {
                out.push(info.clone())
            }
            _ => {
                return Err(AppError::bad_request(format!(
                    "proceso no encontrado: {id}"
                )));
            }
        }
    }
    Ok(out)
}

/// Adjunto tal como queda en una instantánea de bitácora.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct BitacoraAttachmentSnapshot {
    pub file_id: String,
    pub original_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
}

/// Estado completo de una bitácora: lo que se guarda en `bitacora_versions.data` y en
/// `activity_log` (antes/después).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct BitacoraSnapshot {
    pub title: String,
    pub description: Option<String>,
    /// Número de versión de este estado.
    pub version: i32,
    pub author_id: Option<String>,
    /// Procesos vinculados (ordenados por id).
    pub process_ids: Vec<String>,
    pub attachments: Vec<BitacoraAttachmentSnapshot>,
}

impl BitacoraSnapshot {
    pub fn to_value(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or(serde_json::Value::Null)
    }

    /// Solo el contenido comparable entre versiones (sin el número de versión).
    fn content_value(&self) -> serde_json::Value {
        let mut v = self.to_value();
        if let Some(m) = v.as_object_mut() {
            m.remove("version");
        }
        v
    }
}

/// Instantánea completa de una bitácora (para versiones y trazabilidad).
async fn load_snapshot(conn: &mut PgConnection, id: &str) -> AppResult<BitacoraSnapshot> {
    let (title, description, version, author_id, process_ids): (
        String,
        Option<String>,
        i32,
        Option<String>,
        Vec<String>,
    ) = sqlx::query_as(
        "SELECT b.title, b.description, b.version, b.author_id,
                ARRAY(SELECT bp.process_id FROM bitacora_processes bp
                      WHERE bp.bitacora_id = b.id ORDER BY bp.process_id)
         FROM bitacoras b WHERE b.id = $1",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await?;
    let atts = attachments::list(conn, Parent::Bitacora(id)).await?;
    Ok(BitacoraSnapshot {
        title,
        description,
        version,
        author_id,
        process_ids,
        attachments: atts
            .into_iter()
            .map(|a| BitacoraAttachmentSnapshot {
                file_id: a.file_id,
                original_name: a.original_name,
                mime_type: a.mime_type,
                size_bytes: a.size_bytes,
            })
            .collect(),
    })
}

async fn snapshot(conn: &mut PgConnection, id: &str) -> AppResult<serde_json::Value> {
    Ok(load_snapshot(conn, id).await?.to_value())
}

// ───────────────────────── Tipos de la API ─────────────────────────

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BitacoraSummary {
    pub id: String,
    pub title: String,
    pub version: i32,
    pub author_id: Option<String>,
    pub author_name: Option<String>,
    pub processes: Vec<LinkedProcess>,
    pub attachment_count: i64,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BitacoraPage {
    pub items: Vec<BitacoraSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BitacoraDetail {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    pub version: i32,
    pub author_id: Option<String>,
    pub author_name: Option<String>,
    pub processes: Vec<LinkedProcess>,
    pub attachments: Vec<AttachmentView>,
    pub versions_count: i64,
    pub created_at: String,
    pub updated_at: String,
    /// Si quien consulta puede editarla (autor EDITOR+ o ADMIN).
    pub can_edit: bool,
    /// Si puede restaurar una versión anterior (mismas reglas que editar).
    pub can_restore: bool,
    /// Si puede borrarla (ADMIN).
    pub can_delete: bool,
}

#[derive(Debug, Deserialize, IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ListQuery {
    /// Máximo de resultados (por defecto 50, máximo 200).
    pub limit: Option<i64>,
    /// `nextCursor` de la página anterior.
    pub cursor: Option<String>,
    /// Solo las vinculadas a este proceso.
    pub process_id: Option<String>,
    /// Solo las de este autor.
    pub author_id: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CreateBitacora {
    pub title: String,
    pub description: Option<String>,
    #[serde(default)]
    pub process_ids: Vec<String>,
    /// Archivos pendientes subidos por quien crea (`POST /api/files`).
    #[serde(default)]
    pub file_ids: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct UpdateBitacora {
    pub title: Option<String>,
    /// Cadena vacía para quitar la descripción.
    pub description: Option<String>,
    /// Reemplaza los procesos vinculados.
    pub process_ids: Option<Vec<String>>,
    /// Archivos pendientes propios a adjuntar.
    #[serde(default)]
    pub add_file_ids: Vec<String>,
    /// Adjuntos a quitar (se borran).
    #[serde(default)]
    pub remove_file_ids: Vec<String>,
    /// Nota de la versión (motivo del cambio).
    pub note: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct BitacoraVersionSummary {
    pub id: String,
    pub version: i32,
    pub note: Option<String>,
    pub edited_by: Option<String>,
    pub edited_by_name: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct BitacoraVersionDetail {
    pub id: String,
    pub version: i32,
    pub note: Option<String>,
    pub edited_by: Option<String>,
    pub edited_by_name: Option<String>,
    pub created_at: String,
    /// Instantánea: título, descripción, procesos y adjuntos de esa versión.
    #[schema(value_type = BitacoraSnapshot)]
    pub data: sqlx::types::Json<BitacoraSnapshot>,
}

/// Resultado de restaurar una versión.
#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BitacoraRestoreResult {
    pub bitacora: BitacoraDetail,
    /// Versión restaurada.
    pub restored_from: i32,
    /// Procesos de esa versión que no se volvieron a vincular (ya no existen o quien
    /// restaura no puede verlos).
    pub skipped_process_ids: Vec<String>,
}

// ───────────────────────── Handlers ─────────────────────────

async fn load_resource(conn: &mut PgConnection, p: &Principal, id: &str) -> AppResult<Resource> {
    if id.is_empty() || id.len() > MAX_ID {
        return Err(AppError::NotFound);
    }
    let res = ownership::bitacora_resource(conn, &p.org_id, id)
        .await?
        .ok_or(AppError::NotFound)?;
    require_read(p, &res)?;
    Ok(res)
}

/// Autoriza `action` **sin tomar bloqueos** (404 si no es visible, 403 sin permiso). Se
/// repite después con la fila bloqueada.
async fn preauthorize(state: &AppState, p: &Principal, id: &str, action: Action) -> AppResult<()> {
    let mut conn = state.pool.acquire().await?;
    let res = load_resource(&mut conn, p, id).await?;
    can(p, action, &res)?;
    Ok(())
}

async fn process_refs(
    conn: &mut PgConnection,
    org_id: &str,
    ids: &[String],
) -> AppResult<HashMap<String, String>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT id, title FROM processes WHERE id = ANY($1) AND org_id = $2")
            .bind(ids)
            .bind(org_id)
            .fetch_all(conn)
            .await?;
    Ok(rows.into_iter().collect())
}

async fn load_detail(
    conn: &mut PgConnection,
    p: &Principal,
    id: &str,
) -> AppResult<BitacoraDetail> {
    #[allow(clippy::type_complexity)]
    let row: (
        String,
        String,
        Option<String>,
        i32,
        Option<String>,
        Option<String>,
        Vec<String>,
        i64,
        String,
        String,
    ) = sqlx::query_as(concat!(
        "SELECT b.id, b.title, b.description, b.version, b.author_id, u.name,
                ARRAY(SELECT bp.process_id FROM bitacora_processes bp WHERE bp.bitacora_id = b.id),
                (SELECT count(*) FROM bitacora_versions v WHERE v.bitacora_id = b.id), ",
        ts!("b.created_at"),
        ", ",
        ts!("b.updated_at"),
        " FROM bitacoras b LEFT JOIN users u ON u.id = b.author_id
         WHERE b.id = $1 AND b.org_id = $2"
    ))
    .bind(id)
    .bind(&p.org_id)
    .fetch_one(&mut *conn)
    .await?;
    let titles = process_refs(conn, &p.org_id, &row.6).await?;
    let mut processes: Vec<LinkedProcess> = titles
        .into_iter()
        .map(|(id, title)| LinkedProcess { id, title })
        .collect();
    processes.sort_by(|a, b| a.title.cmp(&b.title));
    let attachments = attachments::list(conn, Parent::Bitacora(id)).await?;
    let res = ownership::bitacora_resource(conn, &p.org_id, id)
        .await?
        .ok_or(AppError::NotFound)?;
    let can_edit = can(p, Action::Update, &res).is_ok();
    Ok(BitacoraDetail {
        id: row.0,
        title: row.1,
        description: row.2,
        version: row.3,
        author_id: row.4,
        author_name: row.5,
        processes,
        attachments,
        versions_count: row.7,
        created_at: row.8,
        updated_at: row.9,
        can_edit,
        can_restore: can_edit,
        can_delete: can(p, Action::Delete, &res).is_ok(),
    })
}

/// Lista las bitácoras visibles (todas sus procesos vinculados visibles), de la más reciente a la más antigua.
#[utoipa::path(
    get,
    path = "/bitacora",
    tag = "bitacora",
    params(ListQuery),
    responses((status = 200, body = BitacoraPage), (status = 401), (status = 403)),
    security(("session" = []), ("api_key" = []))
)]
async fn list_bitacoras(
    State(state): State<AppState>,
    Auth(p): Auth,
    Query(q): Query<ListQuery>,
) -> AppResult<Json<BitacoraPage>> {
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Bitacora,
        },
    )?;
    if !p.role.is_internal() {
        return Err(AppError::Forbidden);
    }
    let limit = page_limit(q.limit);
    let mut conn = state.pool.acquire().await?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        String,
        String,
        i32,
        Option<String>,
        Option<String>,
        Vec<String>,
        i64,
        String,
        String,
    )> = sqlx::query_as(concat!(
        "SELECT b.id, b.title, b.version, b.author_id, u.name,
                ARRAY(SELECT bp.process_id FROM bitacora_processes bp WHERE bp.bitacora_id = b.id),
                (SELECT count(*) FROM attachments a WHERE a.bitacora_id = b.id), ",
        ts!("b.created_at"),
        ", ",
        ts!("b.updated_at"),
        " FROM bitacoras b LEFT JOIN users u ON u.id = b.author_id
         WHERE b.org_id = $1
           AND ($2::text IS NULL OR EXISTS (SELECT 1 FROM bitacora_processes bp
                                            WHERE bp.bitacora_id = b.id AND bp.process_id = $2))
           AND ($3::text IS NULL OR b.author_id = $3)
           AND ($4::text IS NULL OR (b.created_at, b.id) <
                (SELECT c.created_at, c.id FROM bitacoras c WHERE c.id = $4 AND c.org_id = $1))
           AND ($5 OR NOT EXISTS (
                SELECT 1 FROM bitacora_processes bp JOIN processes pr ON pr.id = bp.process_id
                WHERE bp.bitacora_id = b.id
                  AND pr.created_by IS DISTINCT FROM $6
                  AND EXISTS (SELECT 1 FROM process_areas pa WHERE pa.process_id = pr.id)
                  AND NOT EXISTS (SELECT 1 FROM process_areas pa
                                  WHERE pa.process_id = pr.id AND pa.area_id = ANY($7))))
         ORDER BY b.created_at DESC, b.id DESC
         LIMIT $8"
    ))
    .bind(&p.org_id)
    .bind(q.process_id.as_deref())
    .bind(q.author_id.as_deref())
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
        rows.last().map(|r| r.0.clone())
    } else {
        None
    };

    // Defensa en profundidad: la decisión final es de `can()`.
    let all_ids: Vec<String> = rows.iter().flat_map(|r| r.5.iter().cloned()).collect();
    let infos = ownership::process_infos(&mut conn, &p.org_id, &all_ids).await?;
    let titles = process_refs(&mut conn, &p.org_id, &all_ids).await?;
    let mut items = Vec::with_capacity(rows.len());
    for r in rows {
        let res = Resource::Bitacora {
            org_id: p.org_id.clone(),
            author_id: r.3.clone(),
            processes: r.5.iter().filter_map(|id| infos.get(id).cloned()).collect(),
        };
        if can(&p, Action::Read, &res).is_err() {
            continue;
        }
        items.push(BitacoraSummary {
            id: r.0,
            title: r.1,
            version: r.2,
            author_id: r.3,
            author_name: r.4,
            processes: r
                .5
                .iter()
                .filter_map(|id| {
                    titles.get(id).map(|t| LinkedProcess {
                        id: id.clone(),
                        title: t.clone(),
                    })
                })
                .collect(),
            attachment_count: r.6,
            created_at: r.7,
            updated_at: r.8,
        });
    }
    Ok(Json(BitacoraPage { items, next_cursor }))
}

/// Detalle de una bitácora (con procesos, adjuntos y número de versiones).
#[utoipa::path(
    get,
    path = "/bitacora/{id}",
    tag = "bitacora",
    params(("id" = String, Path)),
    responses((status = 200, body = BitacoraDetail), (status = 401), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn get_bitacora(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<BitacoraDetail>> {
    let mut conn = state.pool.acquire().await?;
    load_resource(&mut conn, &p, &id).await?;
    Ok(Json(load_detail(&mut conn, &p, &id).await?))
}

/// Crea una bitácora (EDITOR+). Autor = quien la crea.
#[utoipa::path(
    post,
    path = "/bitacora",
    tag = "bitacora",
    request_body = CreateBitacora,
    responses((status = 201, body = BitacoraDetail), (status = 400), (status = 401), (status = 403)),
    security(("session" = []), ("api_key" = []))
)]
async fn create_bitacora(
    State(state): State<AppState>,
    Auth(p): Auth,
    Json(body): Json<CreateBitacora>,
) -> AppResult<(StatusCode, Json<BitacoraDetail>)> {
    can(
        &p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Bitacora,
        },
    )?;
    let title = validate_title(&body.title)?;
    let description = validate_text(
        body.description.as_deref(),
        MAX_DESCRIPTION,
        "la descripción",
    )?;
    let process_ids = validate_ids(&body.process_ids, MAX_PROCESSES, "procesos")?;
    let file_ids = validate_ids(
        &body.file_ids,
        attachments::MAX_FILES_PER_REQUEST,
        "archivos",
    )?;

    let mut tx = state.pool.begin().await?;
    let processes = visible_processes(&mut tx, &p, &process_ids).await?;
    can(
        &p,
        Action::Create,
        &Resource::Bitacora {
            org_id: p.org_id.clone(),
            author_id: Some(p.user_id.clone()),
            processes,
        },
    )?;
    let id: String = sqlx::query_scalar(
        "INSERT INTO bitacoras (org_id, title, description, author_id) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(&p.org_id)
    .bind(&title)
    .bind(&description)
    .bind(&p.user_id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO bitacora_processes (bitacora_id, process_id) SELECT $1, unnest($2::text[])",
    )
    .bind(&id)
    .bind(&process_ids)
    .execute(&mut *tx)
    .await?;
    attachments::attach(&mut tx, &p, Parent::Bitacora(&id), &file_ids).await?;
    let after = snapshot(&mut tx, &id).await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "bitacora",
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(after),
            reason: None,
        },
    )
    .await?;
    let detail = load_detail(&mut tx, &p, &id).await?;
    tx.commit().await?;
    Ok((StatusCode::CREATED, Json(detail)))
}

/// Edita una bitácora (autor EDITOR+ o ADMIN). Guarda la versión anterior.
#[utoipa::path(
    patch,
    path = "/bitacora/{id}",
    tag = "bitacora",
    params(("id" = String, Path)),
    request_body = UpdateBitacora,
    responses(
        (status = 200, body = BitacoraDetail),
        (status = 400),
        (status = 401),
        (status = 403, description = "No es el autor ni ADMIN"),
        (status = 404),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn update_bitacora(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Json(body): Json<UpdateBitacora>,
) -> AppResult<Json<BitacoraDetail>> {
    preauthorize(&state, &p, &id, Action::Update).await?;
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        // Bloquea la fila: dos ediciones simultáneas no pueden tomar el mismo número de versión.
        let locked: Option<i32> = sqlx::query_scalar(
            "SELECT version FROM bitacoras WHERE id = $1 AND org_id = $2 FOR UPDATE",
        )
        .bind(&id)
        .bind(&p.org_id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(current_version) = locked else {
            return Err(AppError::NotFound);
        };
        let res = load_resource(&mut tx, &p, &id).await?;
        can(&p, Action::Update, &res)?;
        let Resource::Bitacora { author_id, .. } = &res else {
            return Err(AppError::NotFound);
        };
        let author_id = author_id.clone();

        let title = body.title.as_deref().map(validate_title).transpose()?;
        let description = body
            .description
            .as_deref()
            .map(|d| validate_text(Some(d), MAX_DESCRIPTION, "la descripción"))
            .transpose()?;
        let note = validate_text(body.note.as_deref(), MAX_NOTE, "la nota")?;
        let process_ids = body
            .process_ids
            .as_deref()
            .map(|ids| validate_ids(ids, MAX_PROCESSES, "procesos"))
            .transpose()?;
        let add = validate_ids(
            &body.add_file_ids,
            attachments::MAX_FILES_PER_REQUEST,
            "archivos",
        )?;
        let remove = validate_ids(
            &body.remove_file_ids,
            attachments::MAX_FILES_PER_REQUEST,
            "archivos",
        )?;
        if title.is_none()
            && description.is_none()
            && process_ids.is_none()
            && add.is_empty()
            && remove.is_empty()
        {
            return Err(AppError::bad_request("no hay cambios"));
        }
        if let Some(ids) = &process_ids {
            let processes = visible_processes(&mut tx, &p, ids).await?;
            // Con los nuevos procesos también debe poder editarla.
            can(
                &p,
                Action::Update,
                &Resource::Bitacora {
                    org_id: p.org_id.clone(),
                    author_id,
                    processes,
                },
            )?;
        }

        let before = snapshot(&mut tx, &id).await?;
        sqlx::query(
            "INSERT INTO bitacora_versions (bitacora_id, version, data, note, edited_by)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(&id)
        .bind(current_version)
        .bind(&before)
        .bind(&note)
        .bind(&p.user_id)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE bitacoras SET
               title = COALESCE($2, title),
               description = CASE WHEN $3 THEN $4 ELSE description END,
               version = version + 1
             WHERE id = $1 AND org_id = $5",
        )
        .bind(&id)
        .bind(&title)
        .bind(description.is_some())
        .bind(description.clone().flatten())
        .bind(&p.org_id)
        .execute(&mut *tx)
        .await?;
        if let Some(ids) = &process_ids {
            sqlx::query("DELETE FROM bitacora_processes WHERE bitacora_id = $1")
                .bind(&id)
                .execute(&mut *tx)
                .await?;
            sqlx::query(
                "INSERT INTO bitacora_processes (bitacora_id, process_id) SELECT $1, unnest($2::text[])",
            )
            .bind(&id)
            .bind(ids)
            .execute(&mut *tx)
            .await?;
        }
        attachments::detach(&mut tx, Parent::Bitacora(&id), &remove).await?;
        attachments::attach(&mut tx, &p, Parent::Bitacora(&id), &add).await?;
        let after = snapshot(&mut tx, &id).await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "bitacora",
                entity_id: &id,
                action: "updated",
                before: Some(before),
                after: Some(after),
                reason: note.as_deref(),
            },
        )
        .await?;
        let detail = load_detail(&mut tx, &p, &id).await?;
        Ok(detail)
    }
    .await;
    let detail = finish_tx(tx, r).await?;
    Ok(Json(detail))
}

/// Borra una bitácora (ADMIN), con sus versiones y adjuntos.
#[utoipa::path(
    delete,
    path = "/bitacora/{id}",
    tag = "bitacora",
    params(("id" = String, Path)),
    responses((status = 204), (status = 401), (status = 403), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn delete_bitacora(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    preauthorize(&state, &p, &id, Action::Delete).await?;
    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        let locked: Option<String> =
            sqlx::query_scalar("SELECT id FROM bitacoras WHERE id = $1 AND org_id = $2 FOR UPDATE")
                .bind(&id)
                .bind(&p.org_id)
                .fetch_optional(&mut *tx)
                .await?;
        if locked.is_none() {
            return Err(AppError::NotFound);
        }
        let res = load_resource(&mut tx, &p, &id).await?;
        can(&p, Action::Delete, &res)?;
        let before = snapshot(&mut tx, &id).await?;
        let keys: Vec<String> = sqlx::query_scalar(
            "DELETE FROM files WHERE id IN (SELECT file_id FROM attachments WHERE bitacora_id = $1)
             RETURNING storage_key",
        )
        .bind(&id)
        .fetch_all(&mut *tx)
        .await?;
        sqlx::query("DELETE FROM bitacoras WHERE id = $1 AND org_id = $2")
            .bind(&id)
            .bind(&p.org_id)
            .execute(&mut *tx)
            .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "bitacora",
                entity_id: &id,
                action: "deleted",
                before: Some(before),
                after: None,
                reason: None,
            },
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

/// Versiones anteriores de una bitácora (más reciente primero).
#[utoipa::path(
    get,
    path = "/bitacora/{id}/versions",
    tag = "bitacora",
    params(("id" = String, Path)),
    responses((status = 200, body = Vec<BitacoraVersionSummary>), (status = 401), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn list_versions(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<Vec<BitacoraVersionSummary>>> {
    let mut conn = state.pool.acquire().await?;
    load_resource(&mut conn, &p, &id).await?;
    let rows: Vec<BitacoraVersionSummary> = sqlx::query_as(concat!(
        "SELECT v.id, v.version, v.note, v.edited_by, u.name AS edited_by_name, ",
        ts!("v.created_at"),
        " AS created_at
         FROM bitacora_versions v LEFT JOIN users u ON u.id = v.edited_by
         WHERE v.bitacora_id = $1 ORDER BY v.version DESC"
    ))
    .bind(&id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(Json(rows))
}

/// Una versión anterior, con su instantánea completa.
#[utoipa::path(
    get,
    path = "/bitacora/{id}/versions/{version}",
    tag = "bitacora",
    params(("id" = String, Path), ("version" = i32, Path)),
    responses((status = 200, body = BitacoraVersionDetail), (status = 401), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn get_version(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, version)): Path<(String, i32)>,
) -> AppResult<Json<BitacoraVersionDetail>> {
    let mut conn = state.pool.acquire().await?;
    load_resource(&mut conn, &p, &id).await?;
    let row: Option<BitacoraVersionDetail> = sqlx::query_as(concat!(
        "SELECT v.id, v.version, v.note, v.edited_by, u.name AS edited_by_name, ",
        ts!("v.created_at"),
        " AS created_at, v.data
         FROM bitacora_versions v LEFT JOIN users u ON u.id = v.edited_by
         WHERE v.bitacora_id = $1 AND v.version = $2"
    ))
    .bind(&id)
    .bind(version)
    .fetch_optional(&mut *conn)
    .await?;
    row.map(Json).ok_or(AppError::NotFound)
}

/// Número de versión en una ruta: un entero o `current` (la vigente).
fn parse_version(raw: &str, current: i32) -> AppResult<i32> {
    if raw == "current" {
        return Ok(current);
    }
    raw.parse::<i32>()
        .ok()
        .filter(|v| *v > 0)
        .ok_or(AppError::NotFound)
}

/// Instantánea de la versión `v`: la vigente o una guardada (404 si no existe).
async fn resolve_version(
    conn: &mut PgConnection,
    id: &str,
    v: i32,
) -> AppResult<(BitacoraSnapshot, bool)> {
    let current = load_snapshot(conn, id).await?;
    if v == current.version {
        return Ok((current, true));
    }
    let data: Option<sqlx::types::Json<BitacoraSnapshot>> = sqlx::query_scalar(
        "SELECT data FROM bitacora_versions WHERE bitacora_id = $1 AND version = $2",
    )
    .bind(id)
    .bind(v)
    .fetch_optional(&mut *conn)
    .await?;
    let mut snap = data.ok_or(AppError::NotFound)?.0;
    snap.version = v;
    Ok((snap, false))
}

async fn current_version(conn: &mut PgConnection, org_id: &str, id: &str) -> AppResult<i32> {
    sqlx::query_scalar("SELECT version FROM bitacoras WHERE id = $1 AND org_id = $2")
        .bind(id)
        .bind(org_id)
        .fetch_optional(&mut *conn)
        .await?
        .ok_or(AppError::NotFound)
}

/// Diferencias por campo entre dos versiones (diff por líneas en título y descripción).
/// `a` y `b` son números de versión o `current`.
#[utoipa::path(
    get,
    path = "/bitacora/{id}/versions/{a}/diff/{b}",
    tag = "bitacora",
    params(
        ("id" = String, Path),
        ("a" = String, Path, description = "Versión de origen (número o `current`)"),
        ("b" = String, Path, description = "Versión de destino (número o `current`)"),
    ),
    responses((status = 200, body = VersionDiff), (status = 401), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn diff_bitacora_versions(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, a, b)): Path<(String, String, String)>,
) -> AppResult<Json<VersionDiff>> {
    let mut conn = state.pool.acquire().await?;
    load_resource(&mut conn, &p, &id).await?;
    let current = current_version(&mut conn, &p.org_id, &id).await?;
    let (va, vb) = (parse_version(&a, current)?, parse_version(&b, current)?);
    let (sa, _) = resolve_version(&mut conn, &id, va).await?;
    let (sb, _) = resolve_version(&mut conn, &id, vb).await?;
    Ok(Json(VersionDiff {
        from: va,
        to: vb,
        changes: field_diff(&sa.content_value(), &sb.content_value()),
    }))
}

/// Restaura título, descripción y procesos vinculados de una versión anterior como una
/// versión nueva (`restored`). Mismos permisos que editar. Solo se vuelven a vincular los
/// procesos que siguen existiendo y que quien restaura puede ver (el resto se informa en
/// `skippedProcessIds`). Los adjuntos no se restauran.
#[utoipa::path(
    post,
    path = "/bitacora/{id}/versions/{version}/restore",
    tag = "bitacora",
    params(("id" = String, Path), ("version" = i32, Path)),
    responses(
        (status = 200, body = BitacoraRestoreResult),
        (status = 400, description = "Es la versión vigente"),
        (status = 401),
        (status = 403, description = "No es el autor ni ADMIN"),
        (status = 404),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn restore_bitacora_version(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path((id, version)): Path<(String, i32)>,
) -> AppResult<Json<BitacoraRestoreResult>> {
    preauthorize(&state, &p, &id, Action::Update).await?;
    let mut tx = state.pool.begin().await?;
    let r = restore_in_tx(&mut tx, &p, &id, version).await;
    Ok(Json(finish_tx(tx, r).await?))
}

async fn restore_in_tx(
    tx: &mut PgConnection,
    p: &Principal,
    id: &str,
    v: i32,
) -> AppResult<BitacoraRestoreResult> {
    let locked: Option<i32> = sqlx::query_scalar(
        "SELECT version FROM bitacoras WHERE id = $1 AND org_id = $2 FOR UPDATE",
    )
    .bind(id)
    .bind(&p.org_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(current) = locked else {
        return Err(AppError::NotFound);
    };
    let res = load_resource(tx, p, id).await?;
    can(p, Action::Update, &res)?;
    let Resource::Bitacora { author_id, .. } = &res else {
        return Err(AppError::NotFound);
    };
    let author_id = author_id.clone();
    let (target, is_current) = resolve_version(tx, id, v).await?;
    if is_current || v == current {
        return Err(AppError::bad_request("esa es la versión vigente"));
    }
    let title = validate_title(&target.title)?;
    let description = validate_text(
        target.description.as_deref(),
        MAX_DESCRIPTION,
        "la descripción",
    )?;

    // Procesos: solo los que existen y quien restaura puede ver.
    let wanted = validate_ids(&target.process_ids, MAX_PROCESSES, "procesos")?;
    let infos = ownership::process_infos(tx, &p.org_id, &wanted).await?;
    let mut kept = Vec::new();
    let mut kept_infos = Vec::new();
    let mut skipped = Vec::new();
    for pid in wanted {
        match infos.get(&pid) {
            Some(info) if can(p, Action::Read, &Resource::Process(info.clone())).is_ok() => {
                kept_infos.push(info.clone());
                kept.push(pid);
            }
            _ => skipped.push(pid),
        }
    }
    // Con los procesos restaurados también debe poder editarla.
    can(
        p,
        Action::Update,
        &Resource::Bitacora {
            org_id: p.org_id.clone(),
            author_id,
            processes: kept_infos,
        },
    )?;

    let before = load_snapshot(tx, id).await?;
    let note = format!("restaurada la versión {v}");
    sqlx::query(
        "INSERT INTO bitacora_versions (bitacora_id, version, data, note, edited_by)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id)
    .bind(current)
    .bind(before.to_value())
    .bind(&note)
    .bind(&p.user_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "UPDATE bitacoras SET title = $2, description = $3, version = version + 1
         WHERE id = $1 AND org_id = $4",
    )
    .bind(id)
    .bind(&title)
    .bind(&description)
    .bind(&p.org_id)
    .execute(&mut *tx)
    .await?;
    sqlx::query("DELETE FROM bitacora_processes WHERE bitacora_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO bitacora_processes (bitacora_id, process_id) SELECT $1, unnest($2::text[])",
    )
    .bind(id)
    .bind(&kept)
    .execute(&mut *tx)
    .await?;
    let mut after = load_snapshot(tx, id).await?.to_value();
    if let Some(m) = after.as_object_mut() {
        m.insert("restoredFrom".into(), serde_json::json!(v));
        if !skipped.is_empty() {
            m.insert("skippedProcessIds".into(), serde_json::json!(skipped));
        }
    }
    activity::record(
        tx,
        p,
        Entry {
            entity_type: "bitacora",
            entity_id: id,
            action: "restored",
            before: Some(before.to_value()),
            after: Some(after),
            reason: Some(&note),
        },
    )
    .await?;
    Ok(BitacoraRestoreResult {
        bitacora: load_detail(tx, p, id).await?,
        restored_from: v,
        skipped_process_ids: skipped,
    })
}

/// Línea de tiempo de una bitácora (`activity_log`).
#[utoipa::path(
    get,
    path = "/bitacora/{id}/activity",
    tag = "bitacora",
    params(("id" = String, Path), TimelineQuery),
    responses((status = 200, body = TimelinePage), (status = 401), (status = 404)),
    security(("session" = []), ("api_key" = []))
)]
async fn bitacora_activity(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Query(q): Query<TimelineQuery>,
) -> AppResult<Json<TimelinePage>> {
    let mut conn = state.pool.acquire().await?;
    load_resource(&mut conn, &p, &id).await?;
    Ok(Json(
        timeline::fetch(&mut conn, &p.org_id, "bitacora", &id, &q).await?,
    ))
}
