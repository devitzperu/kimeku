//! Vinculación de archivos a su recurso padre (proceso, bitácora o paso de historial).
//!
//! Reglas (modelo de pertenencia):
//! - Solo se puede adjuntar un archivo **pendiente** (`status = 'pending'`) de la misma
//!   organización y **subido por el mismo usuario** que adjunta.
//! - Un archivo pertenece a un único padre; al adjuntarlo pasa a `attached`.
//! - Quien llama debe haber comprobado antes, con `kimeku_authz::can`, que el usuario
//!   puede modificar el recurso padre.

use kimeku_authz::Principal;
use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;

use crate::AppError;

/// Recurso padre de un adjunto.
#[derive(Debug, Clone, Copy)]
pub enum Parent<'a> {
    Process(&'a str),
    Bitacora(&'a str),
    HistorialStep(&'a str),
}

impl Parent<'_> {
    fn column(&self) -> &'static str {
        match self {
            Parent::Process(_) => "process_id",
            Parent::Bitacora(_) => "bitacora_id",
            Parent::HistorialStep(_) => "historial_step_id",
        }
    }
    fn id(&self) -> &str {
        match self {
            Parent::Process(id) | Parent::Bitacora(id) | Parent::HistorialStep(id) => id,
        }
    }
}

/// Máximo de archivos por operación.
pub const MAX_FILES_PER_REQUEST: usize = 50;

/// Adjunta `file_ids` a `parent`. Falla (400) si algún archivo no existe, no es del
/// usuario, ya está adjunto o es de otra organización. Usar dentro de la transacción del cambio.
pub async fn attach(
    conn: &mut PgConnection,
    principal: &Principal,
    parent: Parent<'_>,
    file_ids: &[String],
) -> Result<(), AppError> {
    if file_ids.is_empty() {
        return Ok(());
    }
    if file_ids.len() > MAX_FILES_PER_REQUEST {
        return Err(AppError::bad_request("demasiados archivos"));
    }
    let mut ids = file_ids.to_vec();
    ids.sort();
    ids.dedup();
    // Bloquea y marca como adjuntos solo los que cumplen todas las condiciones.
    let updated: Vec<String> = sqlx::query_scalar(
        "UPDATE files SET status = 'attached', attached_at = now()
         WHERE id = ANY($1) AND org_id = $2 AND uploaded_by = $3 AND status = 'pending'
         RETURNING id",
    )
    .bind(&ids)
    .bind(&principal.org_id)
    .bind(&principal.user_id)
    .fetch_all(&mut *conn)
    .await?;
    if updated.len() != ids.len() {
        return Err(AppError::bad_request(
            "uno o más archivos no existen, ya están adjuntos o no los subiste tú",
        ));
    }
    // La columna viene de una lista fija (enum), no de la entrada del usuario.
    let sql = format!(
        "INSERT INTO attachments (file_id, {}) SELECT unnest($1::text[]), $2",
        parent.column()
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(&ids)
        .bind(parent.id())
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Quita adjuntos de un padre (los archivos se borran en cascada y el GC elimina el contenido).
pub async fn detach(
    conn: &mut PgConnection,
    parent: Parent<'_>,
    file_ids: &[String],
) -> Result<(), AppError> {
    if file_ids.is_empty() {
        return Ok(());
    }
    let sql = format!(
        "DELETE FROM files WHERE id IN (SELECT file_id FROM attachments WHERE {} = $1 AND file_id = ANY($2))",
        parent.column()
    );
    sqlx::query(sqlx::AssertSqlSafe(sql))
        .bind(parent.id())
        .bind(file_ids)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// Adjunto tal como se expone en la API.
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentView {
    pub file_id: String,
    pub original_name: String,
    pub mime_type: String,
    pub size_bytes: i64,
    /// URL de descarga (la autorización se verifica al descargar).
    #[sqlx(skip)]
    pub url: String,
}

/// Lista los adjuntos de un padre.
pub async fn list(
    conn: &mut PgConnection,
    parent: Parent<'_>,
) -> Result<Vec<AttachmentView>, AppError> {
    let sql = format!(
        "SELECT f.id AS file_id, f.original_name, f.mime_type, f.size_bytes
         FROM attachments a JOIN files f ON f.id = a.file_id
         WHERE a.{} = $1 ORDER BY a.created_at",
        parent.column()
    );
    let mut rows: Vec<AttachmentView> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(parent.id())
        .fetch_all(&mut *conn)
        .await?;
    for r in &mut rows {
        r.url = format!("/api/files/{}", r.file_id);
    }
    Ok(rows)
}
