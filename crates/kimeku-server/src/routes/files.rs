//! Archivos como entidad: subida (`POST /api/files`), descarga autorizada por el
//! recurso padre (`GET /api/files/{id}`) y borrado de pendientes propios.
//!
//! Seguridad (corrige la v0.1):
//! - El tipo se detecta por contenido; el `Content-Type` del navegador se ignora.
//! - La ruta en disco la genera el servidor (`AAAA/MM/<uuid>`); el nombre original
//!   solo se guarda para mostrarlo.
//! - La descarga busca el padre (proceso, bitácora o paso de historial) y aplica
//!   `can(Read)`; un archivo pendiente solo lo ve quien lo subió.
//! - Todo se descarga como adjunto salvo imágenes rasterizadas y PDF; los SVG
//!   siempre como adjunto, con `nosniff` y `CSP: sandbox`.

use std::path::{Path as FsPath, PathBuf};

use axum::Json;
use axum::body::Body;
use axum::extract::{DefaultBodyLimit, Multipart, Path, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use kimeku_authz::{Action, Kind, Principal, Resource, can};
use serde::Serialize;
use sha2::{Digest, Sha256};
use tokio::io::AsyncWriteExt;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::activity::{self, Entry};
use crate::domain::files::detect::{self, Detection, FileType, TextSniffer};
use crate::domain::files::{self as fdom, ownership};
use crate::{AppError, AppResult, AppState};

/// Archivos pendientes (sin adjuntar) por usuario.
pub const MAX_PENDING_FILES: i64 = 100;
/// Bytes pendientes (sin adjuntar) por usuario.
pub const MAX_PENDING_BYTES: i64 = 1024 * 1024 * 1024;

/// Pendientes del usuario: `(cantidad, bytes)`.
async fn pending_usage(
    conn: &mut sqlx::PgConnection,
    org_id: &str,
    user_id: &str,
) -> sqlx::Result<(i64, i64)> {
    sqlx::query_as(
        "SELECT count(*), coalesce(sum(size_bytes), 0)::bigint FROM files
          WHERE uploaded_by = $1 AND org_id = $2 AND status = 'pending'",
    )
    .bind(user_id)
    .bind(org_id)
    .fetch_one(conn)
    .await
}

fn quota_exceeded(count: i64, bytes: i64, new_bytes: i64) -> bool {
    count >= MAX_PENDING_FILES || bytes.saturating_add(new_bytes) > MAX_PENDING_BYTES
}

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(upload))
        .routes(routes!(download, delete_pending))
        // El límite lo aplican la capa global (max_upload_mb + 1 MiB) y la subida
        // en streaming (max_upload_mb exacto); el límite de 2 MiB de axum no aplica aquí.
        .layer(DefaultBodyLimit::disable())
}

/// Formulario de subida (solo para la documentación OpenAPI).
#[derive(ToSchema)]
#[allow(dead_code)]
pub struct UploadForm {
    /// Contenido del archivo. Tipos permitidos: png, jpeg, webp, gif, pdf, zip, svg,
    /// txt, md, csv, json, sql (detectados por contenido).
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadedFile {
    pub id: String,
    pub original_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
}

/// Borra el temporal si la subida no llega a completarse.
struct TempGuard(Option<PathBuf>);

impl Drop for TempGuard {
    fn drop(&mut self) {
        if let Some(p) = self.0.take() {
            let _ = std::fs::remove_file(p);
        }
    }
}

fn multipart_err(e: axum::extract::multipart::MultipartError) -> AppError {
    if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
        AppError::PayloadTooLarge
    } else {
        AppError::bad_request("formulario multipart no válido")
    }
}

fn io_err(e: std::io::Error) -> AppError {
    AppError::Internal(e.into())
}

/// Sube un archivo. Queda `pending` hasta que se adjunte a un proceso, bitácora o paso
/// de historial (enviando su `id`); los pendientes de más de 24 h se borran solos.
#[utoipa::path(
    post,
    path = "/files",
    tag = "archivos",
    request_body(content = UploadForm, content_type = "multipart/form-data"),
    responses(
        (status = 201, body = UploadedFile),
        (status = 400, description = "Formulario no válido o archivo vacío"),
        (status = 401),
        (status = 403),
        (status = 413, description = "Supera max_upload_mb"),
        (status = 415, description = "Tipo no permitido"),
        (status = 429, description = "Demasiados archivos pendientes (máx. 100 o 1 GiB por usuario)"),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn upload(
    State(state): State<AppState>,
    crate::auth::Auth(p): crate::auth::Auth,
    mut multipart: Multipart,
) -> AppResult<(StatusCode, Json<UploadedFile>)> {
    can(
        &p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::File,
        },
    )?;
    // Cuota de pendientes: comprobación barata antes de leer el cuerpo (se repite al guardar).
    {
        let mut conn = state.pool.acquire().await?;
        let (count, bytes) = pending_usage(&mut conn, &p.org_id, &p.user_id).await?;
        if quota_exceeded(count, bytes, 1) {
            return Err(AppError::TooManyRequests);
        }
    }
    let max_bytes = state.config.max_upload_mb * 1024 * 1024;
    let data_dir = state.config.data_dir.clone();
    let tmp_dir = fdom::tmp_root(&data_dir);
    tokio::fs::create_dir_all(&tmp_dir).await.map_err(io_err)?;

    let mut received: Option<(TempGuard, String, u64, [u8; 32], Detection)> = None;
    while let Some(mut field) = multipart.next_field().await.map_err(multipart_err)? {
        if field.name() != Some("file") {
            // Campos extra: se descartan (consumiéndolos).
            while field.chunk().await.map_err(multipart_err)?.is_some() {}
            continue;
        }
        if received.is_some() {
            return Err(AppError::bad_request(
                "solo se admite un archivo por petición",
            ));
        }
        let original_name = fdom::sanitize_name(field.file_name().unwrap_or(""));
        let tmp_path = tmp_dir.join(uuid::Uuid::now_v7().hyphenated().to_string());
        let guard = TempGuard(Some(tmp_path.clone()));
        let mut out = tokio::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .await
            .map_err(io_err)?;
        let mut hasher = Sha256::new();
        let mut sniffer = TextSniffer::default();
        let mut head: Vec<u8> = Vec::with_capacity(detect::HEAD_LEN);
        let mut size: u64 = 0;
        while let Some(chunk) = field.chunk().await.map_err(multipart_err)? {
            size += chunk.len() as u64;
            if size > max_bytes {
                return Err(AppError::PayloadTooLarge);
            }
            if head.len() < detect::HEAD_LEN {
                let take = (detect::HEAD_LEN - head.len()).min(chunk.len());
                head.extend_from_slice(&chunk[..take]);
            }
            hasher.update(&chunk);
            sniffer.feed(&chunk);
            out.write_all(&chunk).await.map_err(io_err)?;
        }
        out.flush().await.map_err(io_err)?;
        out.sync_all().await.map_err(io_err)?;
        drop(out);
        if size == 0 {
            return Err(AppError::bad_request("el archivo está vacío"));
        }
        let detection = detect::detect(&head, sniffer.finish(), &original_name);
        received = Some((
            guard,
            original_name,
            size,
            hasher.finalize().into(),
            detection,
        ));
    }
    let Some((mut guard, original_name, size, sha256, detection)) = received else {
        return Err(AppError::bad_request("falta el campo 'file'"));
    };
    let Detection::Allowed(ftype) = detection else {
        return Err(AppError::UnsupportedMediaType);
    };

    // Ubicación definitiva: solo componentes generados por el servidor.
    let storage_key = fdom::new_storage_key();
    let final_path = fdom::files_root(&data_dir).join(&storage_key);
    if let Some(parent) = final_path.parent() {
        tokio::fs::create_dir_all(parent).await.map_err(io_err)?;
    }
    let tmp_path = guard.0.take().expect("temporal presente");
    if let Err(e) = tokio::fs::rename(&tmp_path, &final_path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(io_err(e));
    }

    let size_i64 = size as i64;
    let res = async {
        let mut tx = state.pool.begin().await?;
        // Serializa las subidas del mismo usuario para que la cuota no se pueda rebasar en
        // paralelo.
        sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('kimeku:files_pending:' || $1, 0))")
            .bind(&p.user_id)
            .execute(&mut *tx)
            .await?;
        let (count, bytes) = pending_usage(&mut tx, &p.org_id, &p.user_id).await?;
        if quota_exceeded(count, bytes, size_i64) {
            tx.rollback().await?;
            return Err(AppError::TooManyRequests);
        }
        let id: String = sqlx::query_scalar(
            "INSERT INTO files (org_id, uploaded_by, storage_key, original_name, mime_type, size_bytes, sha256, status)
             VALUES ($1, $2, $3, $4, $5, $6, $7, 'pending') RETURNING id",
        )
        .bind(&p.org_id)
        .bind(&p.user_id)
        .bind(&storage_key)
        .bind(&original_name)
        .bind(ftype.mime())
        .bind(size_i64)
        .bind(&sha256[..])
        .fetch_one(&mut *tx)
        .await?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "file",
                entity_id: &id,
                action: "created",
                before: None,
                after: Some(serde_json::json!({
                    "originalName": original_name,
                    "mimeType": ftype.mime(),
                    "sizeBytes": size_i64,
                    "sha256": hex::encode(sha256),
                })),
                reason: None,
            },
        )
        .await?;
        tx.commit().await?;
        Ok::<_, AppError>(id)
    }
    .await;
    let id = match res {
        Ok(id) => id,
        Err(e) => {
            let _ = tokio::fs::remove_file(&final_path).await;
            return Err(e);
        }
    };
    Ok((
        StatusCode::CREATED,
        Json(UploadedFile {
            id,
            original_name,
            mime_type: ftype.mime().to_owned(),
            size_bytes: size_i64,
        }),
    ))
}

#[derive(sqlx::FromRow)]
struct FileRow {
    id: String,
    uploaded_by: Option<String>,
    storage_key: String,
    original_name: String,
    mime_type: String,
    status: String,
}

async fn load_file(state: &AppState, p: &Principal, id: &str) -> AppResult<FileRow> {
    if id.is_empty() || id.len() > 64 {
        return Err(AppError::NotFound);
    }
    sqlx::query_as(
        "SELECT id, uploaded_by, storage_key, original_name, mime_type, status
         FROM files WHERE id = $1 AND org_id = $2",
    )
    .bind(id)
    .bind(&p.org_id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)
}

/// Comprueba que `p` puede leer el archivo (pendiente: solo quien lo subió;
/// adjunto: `can(Read)` sobre el padre). No visible → 404.
async fn authorize_read(state: &AppState, p: &Principal, f: &FileRow) -> AppResult<()> {
    let ok = if f.status == "pending" {
        can(
            p,
            Action::Read,
            &Resource::PendingFile {
                org_id: p.org_id.clone(),
                uploaded_by: f.uploaded_by.clone(),
            },
        )
        .is_ok()
    } else {
        let mut conn = state.pool.acquire().await?;
        match ownership::attached_parent_resource(&mut conn, &p.org_id, &f.id).await? {
            Some(parent) => can(p, Action::Read, &parent).is_ok(),
            None => false,
        }
    };
    if ok { Ok(()) } else { Err(AppError::NotFound) }
}

/// Abre un archivo guardado sin seguir enlaces simbólicos y solo dentro de `files/`.
async fn open_stored(data_dir: &FsPath, storage_key: &str) -> AppResult<(tokio::fs::File, u64)> {
    if !fdom::valid_storage_key(storage_key) {
        tracing::error!(storage_key, "clave de almacenamiento no válida");
        return Err(AppError::NotFound);
    }
    let path = fdom::files_root(data_dir).join(storage_key);
    let meta = match tokio::fs::symlink_metadata(&path).await {
        Ok(m) if m.file_type().is_file() => m,
        _ => {
            tracing::error!(storage_key, "archivo ausente en disco");
            return Err(AppError::NotFound);
        }
    };
    let file = tokio::fs::File::open(&path).await.map_err(|e| {
        tracing::error!(storage_key, error = %e, "no se pudo abrir el archivo");
        AppError::NotFound
    })?;
    Ok((file, meta.len()))
}

/// Descarga un archivo. Autorización por el recurso padre; `CLIENT` solo accede a
/// archivos de procesos compartidos con su cliente.
#[utoipa::path(
    get,
    path = "/files/{id}",
    tag = "archivos",
    params(("id" = String, Path, description = "Id del archivo")),
    responses(
        (status = 200, description = "Contenido del archivo", content_type = "application/octet-stream"),
        (status = 401),
        (status = 404, description = "No existe o no es visible"),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn download(
    State(state): State<AppState>,
    crate::auth::Auth(p): crate::auth::Auth,
    Path(id): Path<String>,
) -> AppResult<Response> {
    // Scope de API key `read:files` (además del permiso sobre el padre).
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::File,
        },
    )?;
    let f = load_file(&state, &p, &id).await?;
    authorize_read(&state, &p, &f).await?;
    let Some(ftype) = FileType::from_mime(&f.mime_type) else {
        tracing::error!(file_id = %f.id, mime = %f.mime_type, "tipo guardado desconocido");
        return Err(AppError::NotFound);
    };
    let (file, len) = open_stored(&state.config.data_dir, &f.storage_key).await?;

    if f.status == "attached" {
        let mut conn = state.pool.acquire().await?;
        activity::record(
            &mut conn,
            &p,
            Entry {
                entity_type: "file",
                entity_id: &f.id,
                action: "downloaded",
                before: None,
                after: None,
                reason: None,
            },
        )
        .await?;
    }

    let disposition = fdom::content_disposition(ftype.inline_safe(), &f.original_name);
    let mut resp = Body::from_stream(tokio_util::io::ReaderStream::new(file)).into_response();
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(ftype.content_type()),
    );
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(len));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("sandbox; default-src 'none'"),
    );
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, max-age=300"),
    );
    h.insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&disposition).map_err(|e| AppError::Internal(e.into()))?,
    );
    Ok(resp)
}

/// Borra un archivo pendiente propio (subido y aún no adjuntado).
#[utoipa::path(
    delete,
    path = "/files/{id}",
    tag = "archivos",
    params(("id" = String, Path, description = "Id del archivo")),
    responses(
        (status = 204),
        (status = 401),
        (status = 404, description = "No existe o no es un pendiente propio"),
        (status = 409, description = "Ya está adjunto"),
    ),
    security(("session" = []), ("api_key" = []))
)]
async fn delete_pending(
    State(state): State<AppState>,
    crate::auth::Auth(p): crate::auth::Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    let f = load_file(&state, &p, &id).await?;
    let pending_res = Resource::PendingFile {
        org_id: p.org_id.clone(),
        uploaded_by: f.uploaded_by.clone(),
    };
    if f.status != "pending" {
        // Solo quien lo subió sabe que existe; para el resto es invisible.
        return if f.uploaded_by.as_deref() == Some(p.user_id.as_str()) && p.role.is_internal() {
            Err(AppError::Conflict(
                "el archivo ya está adjunto; quítalo desde su recurso".into(),
            ))
        } else {
            Err(AppError::NotFound)
        };
    }
    if can(&p, Action::Read, &pending_res).is_err() {
        return Err(AppError::NotFound);
    }
    can(&p, Action::Delete, &pending_res)?;

    let mut tx = state.pool.begin().await?;
    let key: Option<String> = sqlx::query_scalar(
        "DELETE FROM files WHERE id = $1 AND org_id = $2 AND status = 'pending' RETURNING storage_key",
    )
    .bind(&f.id)
    .bind(&p.org_id)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(key) = key else {
        return Err(AppError::Conflict("el archivo ya está adjunto".into()));
    };
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "file",
            entity_id: &f.id,
            action: "deleted",
            before: Some(serde_json::json!({
                "originalName": f.original_name,
                "mimeType": f.mime_type,
            })),
            after: None,
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    fdom::remove_stored(&state.config.data_dir, &key).await;
    Ok(StatusCode::NO_CONTENT)
}
