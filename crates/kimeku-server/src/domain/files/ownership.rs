//! Carga de datos de pertenencia (para `kimeku_authz::can`) de procesos, bitácoras,
//! historiales y del padre de un archivo adjunto.

use std::collections::HashMap;

use kimeku_authz::{ProcessInfo, Resource};
use sqlx::PgConnection;

/// Datos de pertenencia de los procesos `ids` de la organización `org_id`.
/// Los ids que no existen (o son de otra organización) no aparecen en el resultado.
pub async fn process_infos(
    conn: &mut PgConnection,
    org_id: &str,
    ids: &[String],
) -> sqlx::Result<HashMap<String, ProcessInfo>> {
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    #[allow(clippy::type_complexity)]
    let rows: Vec<(String, String, Option<String>, Vec<String>, Vec<String>)> = sqlx::query_as(
        "SELECT p.id, p.org_id, p.created_by,
                ARRAY(SELECT pa.area_id FROM process_areas pa WHERE pa.process_id = p.id),
                ARRAY(SELECT pc.client_id FROM process_clients pc WHERE pc.process_id = p.id)
         FROM processes p
         WHERE p.id = ANY($1) AND p.org_id = $2",
    )
    .bind(ids)
    .bind(org_id)
    .fetch_all(&mut *conn)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(id, org_id, created_by, area_ids, client_ids)| {
            (
                id,
                ProcessInfo {
                    org_id,
                    created_by,
                    area_ids,
                    client_ids,
                },
            )
        })
        .collect())
}

/// Un único proceso.
pub async fn process_info(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
) -> sqlx::Result<Option<ProcessInfo>> {
    let mut m = process_infos(conn, org_id, &[id.to_owned()]).await?;
    Ok(m.remove(id))
}

/// Recurso de autorización de una bitácora (con sus procesos vinculados).
pub async fn bitacora_resource(
    conn: &mut PgConnection,
    org_id: &str,
    bitacora_id: &str,
) -> sqlx::Result<Option<Resource>> {
    let row: Option<(String, Option<String>, Vec<String>)> = sqlx::query_as(
        "SELECT b.org_id, b.author_id,
                ARRAY(SELECT bp.process_id FROM bitacora_processes bp WHERE bp.bitacora_id = b.id)
         FROM bitacoras b WHERE b.id = $1 AND b.org_id = $2",
    )
    .bind(bitacora_id)
    .bind(org_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((org, author_id, process_ids)) = row else {
        return Ok(None);
    };
    let infos = process_infos(conn, org_id, &process_ids).await?;
    Ok(Some(Resource::Bitacora {
        org_id: org,
        author_id,
        processes: infos.into_values().collect(),
    }))
}

/// Recurso de autorización de un historial (proceso ejecutado + dueño).
pub async fn historial_resource(
    conn: &mut PgConnection,
    org_id: &str,
    historial_id: &str,
) -> sqlx::Result<Option<Resource>> {
    let row: Option<(String, Option<String>)> = sqlx::query_as(
        "SELECT process_id, owner_id FROM historiales WHERE id = $1 AND org_id = $2",
    )
    .bind(historial_id)
    .bind(org_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((process_id, owner_id)) = row else {
        return Ok(None);
    };
    let Some(process) = process_info(conn, org_id, &process_id).await? else {
        return Ok(None);
    };
    Ok(Some(Resource::Historial { process, owner_id }))
}

/// Padre de un archivo adjunto, como recurso de autorización. `None` si el archivo no
/// está adjunto a nada (huérfano) o el padre no es de la organización.
pub async fn attached_parent_resource(
    conn: &mut PgConnection,
    org_id: &str,
    file_id: &str,
) -> sqlx::Result<Option<Resource>> {
    let row: Option<(Option<String>, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT a.process_id, a.bitacora_id, hs.historial_id
         FROM attachments a
         LEFT JOIN historial_steps hs ON hs.id = a.historial_step_id
         WHERE a.file_id = $1",
    )
    .bind(file_id)
    .fetch_optional(&mut *conn)
    .await?;
    match row {
        Some((Some(pid), _, _)) => Ok(process_info(conn, org_id, &pid)
            .await?
            .map(Resource::Process)),
        Some((_, Some(bid), _)) => bitacora_resource(conn, org_id, &bid).await,
        Some((_, _, Some(hid))) => historial_resource(conn, org_id, &hid).await,
        _ => Ok(None),
    }
}
