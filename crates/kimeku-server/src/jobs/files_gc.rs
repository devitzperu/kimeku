//! Limpieza de archivos (cada hora, con lock asesor):
//! - borra los `pending` de más de 24 h (fila + disco);
//! - borra filas `attached` sin adjunto (su padre se borró en cascada);
//! - borra del disco los archivos sin fila y los temporales viejos de `tmp/`.
//!
//! Nunca sigue enlaces simbólicos y solo opera dentro de `{data_dir}/files` y
//! `{data_dir}/tmp`, sobre nombres con la forma generada por el servidor.

use std::path::Path;
use std::time::{Duration, SystemTime};

use sqlx::Connection;

use crate::AppState;
use crate::activity::{self, Entry};
use crate::domain::files as fdom;
use crate::domain::flows::store::finish_tx;

/// Clave del lock asesor de esta tarea ("KMKFGC").
pub const LOCK_KEY: i64 = 0x4B4D_4B46_4743;
const INTERVAL: Duration = Duration::from_secs(60 * 60);
/// Archivos en disco sin fila más jóvenes que esto se respetan (subida en curso:
/// el archivo se mueve a su sitio justo antes de insertar la fila).
const DISK_GRACE: Duration = Duration::from_secs(60 * 60);
const TMP_MAX_AGE: Duration = Duration::from_secs(24 * 60 * 60);
const BATCH: i64 = 500;

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        // Pequeño retraso para no competir con el arranque.
        tokio::time::sleep(Duration::from_secs(60)).await;
        let mut tick = tokio::time::interval(INTERVAL);
        loop {
            tick.tick().await;
            match run_once(&state).await {
                Ok(Some(stats)) => tracing::info!(?stats, "limpieza de archivos"),
                Ok(None) => {}
                Err(e) => tracing::error!(error = ?e, "limpieza de archivos falló"),
            }
        }
    });
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct GcStats {
    /// Filas borradas (pendientes vencidos + adjuntos huérfanos).
    pub rows_deleted: u64,
    /// Archivos borrados del disco.
    pub disk_deleted: u64,
}

/// Ejecuta una pasada. `None` si otra instancia tiene el lock.
pub async fn run_once(state: &AppState) -> anyhow::Result<Option<GcStats>> {
    let data_dir = state.config.data_dir.clone();
    let mut stats = GcStats::default();
    let ran = crate::jobs::with_advisory_lock(&state.pool, LOCK_KEY, async |conn| {
        // 1) Filas vencidas o huérfanas, por lotes.
        loop {
            let mut tx = conn.begin().await?;
            let r: anyhow::Result<_> = async {
                let rows: Vec<(String, String, String, String)> = sqlx::query_as(
                    "DELETE FROM files WHERE id IN (
                       SELECT f.id FROM files f
                       WHERE (f.status = 'pending' AND f.created_at < now() - interval '24 hours')
                          OR (f.status = 'attached'
                              AND NOT EXISTS (SELECT 1 FROM attachments a WHERE a.file_id = f.id)
                              AND NOT EXISTS (SELECT 1 FROM users u WHERE u.avatar_file_id = f.id))
                       LIMIT $1 FOR UPDATE SKIP LOCKED)
                     RETURNING id, org_id, storage_key, status",
                )
                .bind(BATCH)
                .fetch_all(&mut *tx)
                .await?;
                for (id, org_id, _, status) in &rows {
                    activity::record_system(
                        &mut tx,
                        org_id,
                        Entry {
                            entity_type: "file",
                            entity_id: id,
                            action: "deleted",
                            before: Some(serde_json::json!({ "status": status })),
                            after: None,
                            reason: Some(if status == "pending" {
                                "pendiente sin adjuntar por más de 24 h"
                            } else {
                                "su recurso padre fue eliminado"
                            }),
                        },
                    )
                    .await?;
                }
                Ok(rows)
            }
            .await;
            let rows = finish_tx(tx, r).await?;
            stats.rows_deleted += rows.len() as u64;
            for (_, _, key, _) in &rows {
                if fdom::remove_stored(&data_dir, key).await {
                    stats.disk_deleted += 1;
                }
            }
            if (rows.len() as i64) < BATCH {
                break;
            }
        }

        // 2) Archivos en disco sin fila.
        let root = fdom::files_root(&data_dir);
        let candidates = tokio::task::spawn_blocking(move || scan_old_files(&root)).await??;
        for chunk in candidates.chunks(BATCH as usize) {
            let known: Vec<String> =
                sqlx::query_scalar("SELECT storage_key FROM files WHERE storage_key = ANY($1)")
                    .bind(chunk)
                    .fetch_all(&mut *conn)
                    .await?;
            for key in chunk {
                if !known.contains(key) && fdom::remove_stored(&data_dir, key).await {
                    stats.disk_deleted += 1;
                }
            }
        }

        // 3) Temporales abandonados.
        let tmp = fdom::tmp_root(&data_dir);
        stats.disk_deleted += tokio::task::spawn_blocking(move || clean_tmp(&tmp)).await??;
        Ok(())
    })
    .await?;
    Ok(ran.then_some(stats))
}

fn older_than(meta: &std::fs::Metadata, age: Duration) -> bool {
    meta.modified()
        .ok()
        .and_then(|m| SystemTime::now().duration_since(m).ok())
        .is_some_and(|d| d > age)
}

/// Recorre `files/AAAA/MM/<uuid>` (sin seguir enlaces) y devuelve las claves de los
/// archivos regulares con más de [`DISK_GRACE`] de antigüedad.
fn scan_old_files(root: &Path) -> std::io::Result<Vec<String>> {
    let mut out = Vec::new();
    let Ok(meta) = std::fs::symlink_metadata(root) else {
        return Ok(out);
    };
    if !meta.is_dir() {
        return Ok(out);
    }
    for y in std::fs::read_dir(root)? {
        let y = y?;
        if !y.file_type()?.is_dir() {
            continue;
        }
        let Some(yname) = y.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        for m in std::fs::read_dir(y.path())? {
            let m = m?;
            if !m.file_type()?.is_dir() {
                continue;
            }
            let Some(mname) = m.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            for f in std::fs::read_dir(m.path())? {
                let f = f?;
                // DirEntry::file_type no sigue enlaces simbólicos.
                if !f.file_type()?.is_file() {
                    continue;
                }
                let Some(fname) = f.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                let key = format!("{yname}/{mname}/{fname}");
                if fdom::valid_storage_key(&key)
                    && older_than(&std::fs::symlink_metadata(f.path())?, DISK_GRACE)
                {
                    out.push(key);
                }
            }
        }
    }
    Ok(out)
}

/// Borra de `tmp/` los archivos regulares con nombre UUID de más de 24 h.
fn clean_tmp(tmp: &Path) -> std::io::Result<u64> {
    let mut n = 0;
    let Ok(meta) = std::fs::symlink_metadata(tmp) else {
        return Ok(0);
    };
    if !meta.is_dir() {
        return Ok(0);
    }
    for e in std::fs::read_dir(tmp)? {
        let e = e?;
        if !e.file_type()?.is_file() {
            continue;
        }
        let is_uuid = e
            .file_name()
            .to_str()
            .is_some_and(|s| uuid::Uuid::parse_str(s).is_ok());
        if is_uuid
            && older_than(&std::fs::symlink_metadata(e.path())?, TMP_MAX_AGE)
            && std::fs::remove_file(e.path()).is_ok()
        {
            n += 1;
        }
    }
    Ok(n)
}
