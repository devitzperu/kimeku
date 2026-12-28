//! Acceso a datos de flows compartido por la API y el motor.

use kimeku_authz::{Action, Principal, ProcessInfo, Resource, can};
use serde_json::Value;
use sqlx::PgConnection;

use kimeku_core::crypto::Keyring;

use super::secrets;
use crate::AppError;

/// Canal de LISTEN/NOTIFY para despertar al worker.
pub const NOTIFY_CHANNEL: &str = "kimeku_flows";

/// Fila de `flow_definitions` (sin el hash del token).
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct FlowRow {
    pub id: String,
    pub org_id: String,
    pub process_id: String,
    pub name: String,
    pub version: i32,
    pub nodes: Value,
    pub edges: Value,
    pub triggers: Value,
    pub active: bool,
    pub has_webhook: bool,
    pub version_note: Option<String>,
    pub created_by: Option<String>,
    pub updated_by: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

pub const FLOW_COLUMNS: &str = concat!(
    "f.id, f.org_id, f.process_id, f.name, f.version, f.nodes, f.edges, f.triggers, f.active, ",
    "(f.webhook_token_hash IS NOT NULL) AS has_webhook, f.version_note, f.created_by, f.updated_by, ",
    ts!("f.created_at"),
    " AS created_at, ",
    ts!("f.updated_at"),
    " AS updated_at"
);

/// Carga un flow de la organización.
pub async fn load_flow(
    conn: &mut PgConnection,
    org_id: &str,
    id: &str,
    lock: Lock,
) -> Result<Option<FlowRow>, sqlx::Error> {
    let suffix = match lock {
        Lock::None => "",
        Lock::Update => " FOR UPDATE",
        Lock::Share => " FOR SHARE",
    };
    // Solo se interpolan constantes (lista fija de columnas y cláusula de bloqueo).
    let sql = format!(
        "SELECT {FLOW_COLUMNS} FROM flow_definitions f WHERE f.id = $1 AND f.org_id = $2{suffix}"
    );
    sqlx::query_as::<_, FlowRow>(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .bind(org_id)
        .fetch_optional(conn)
        .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    None,
    Update,
    Share,
}

/// Datos de pertenencia del proceso (para `kimeku_authz`).
pub async fn load_process_info(
    conn: &mut PgConnection,
    org_id: &str,
    process_id: &str,
) -> Result<Option<ProcessInfo>, sqlx::Error> {
    let row: Option<(String, Option<String>)> =
        sqlx::query_as("SELECT org_id, created_by FROM processes WHERE id = $1 AND org_id = $2")
            .bind(process_id)
            .bind(org_id)
            .fetch_optional(&mut *conn)
            .await?;
    let Some((org_id, created_by)) = row else {
        return Ok(None);
    };
    let area_ids: Vec<String> =
        sqlx::query_scalar("SELECT area_id FROM process_areas WHERE process_id = $1")
            .bind(process_id)
            .fetch_all(&mut *conn)
            .await?;
    let client_ids: Vec<String> =
        sqlx::query_scalar("SELECT client_id FROM process_clients WHERE process_id = $1")
            .bind(process_id)
            .fetch_all(&mut *conn)
            .await?;
    Ok(Some(ProcessInfo {
        org_id,
        created_by,
        area_ids,
        client_ids,
    }))
}

/// Carga el flow y verifica `action`. 404 si no existe o no es visible; 403 si es visible
/// pero no se tiene permiso para la acción.
pub async fn authorize_flow(
    conn: &mut PgConnection,
    p: &Principal,
    flow_id: &str,
    action: Action,
    lock: Lock,
) -> Result<(FlowRow, ProcessInfo), AppError> {
    let flow = load_flow(conn, &p.org_id, flow_id, lock)
        .await?
        .ok_or(AppError::NotFound)?;
    let info = load_process_info(conn, &p.org_id, &flow.process_id)
        .await?
        .ok_or(AppError::NotFound)?;
    let res = Resource::Flow {
        process: info.clone(),
    };
    if can(p, Action::Read, &res).is_err() {
        return Err(AppError::NotFound);
    }
    can(p, action, &res)?;
    Ok((flow, info))
}

/// Guarda la versión actual del flow en `flow_versions` si aún no está.
/// Llamar con la fila del flow bloqueada.
///
/// Los valores de cabeceras que sigan en texto plano (definiciones anteriores al cifrado)
/// se cifran en la instantánea (ver `secrets`).
pub async fn ensure_version_snapshot(
    conn: &mut PgConnection,
    keyring: &Keyring,
    flow_id: &str,
) -> Result<(), AppError> {
    let missing: Option<Value> = sqlx::query_scalar(
        "SELECT f.nodes FROM flow_definitions f
          WHERE f.id = $1
            AND NOT EXISTS (SELECT 1 FROM flow_versions v WHERE v.flow_id = f.id AND v.version = f.version)",
    )
    .bind(flow_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(nodes) = missing else {
        return Ok(());
    };
    let nodes = secrets::seal_plain_json(keyring, &nodes)?;
    sqlx::query(
        "INSERT INTO flow_versions (flow_id, version, name, nodes, edges, triggers, note, edited_by)
         SELECT id, version, name, $2, edges, triggers, version_note, coalesce(updated_by, created_by)
         FROM flow_definitions WHERE id = $1
         ON CONFLICT (flow_id, version) DO NOTHING",
    )
    .bind(flow_id)
    .bind(&nodes)
    .execute(conn)
    .await?;
    Ok(())
}

/// Encola una ejecución de la versión actual del flow (la fila debe estar bloqueada
/// `FOR SHARE` o `FOR UPDATE`). Despierta al worker con NOTIFY al confirmar la transacción.
pub async fn enqueue(
    conn: &mut PgConnection,
    keyring: &Keyring,
    flow: &FlowRow,
    triggered_by: &str,
    user_id: Option<&str>,
    input: Value,
) -> Result<String, AppError> {
    ensure_version_snapshot(&mut *conn, keyring, &flow.id).await?;
    let id: String = sqlx::query_scalar(
        "INSERT INTO flow_executions (org_id, flow_id, flow_version, status, triggered_by, triggered_by_user, input)
         VALUES ($1, $2, $3, 'PENDING', $4, $5, $6) RETURNING id",
    )
    .bind(&flow.org_id)
    .bind(&flow.id)
    .bind(flow.version)
    .bind(triggered_by)
    .bind(user_id)
    .bind(&input)
    .fetch_one(&mut *conn)
    .await?;
    notify(conn, &id).await?;
    Ok(id)
}

/// `pg_notify` (se entrega al confirmar la transacción).
pub async fn notify(conn: &mut PgConnection, payload: &str) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(NOTIFY_CHANNEL)
        .bind(payload)
        .execute(conn)
        .await?;
    Ok(())
}

/// Cierra la transacción de un handler: `COMMIT` si `r` es `Ok`, `ROLLBACK` **explícito**
/// si es `Err`.
///
/// Es higiene, no la corrección de una fuga: al soltar una `sqlx::Transaction` sin cerrarla,
/// sqlx encola el `ROLLBACK` y (en 0.9) lo envía al devolver la conexión al pool, que la
/// verifica antes de reutilizarla, así que los bloqueos (`FOR UPDATE`) se liberan enseguida.
/// Cerrar explícitamente deja claro en el código dónde termina cada transacción, registra
/// los errores del `ROLLBACK` y no depende de ese detalle de implementación.
pub async fn finish_tx<T, E: From<sqlx::Error>>(
    tx: sqlx::Transaction<'_, sqlx::Postgres>,
    r: Result<T, E>,
) -> Result<T, E> {
    match r {
        Ok(v) => {
            tx.commit().await?;
            Ok(v)
        }
        Err(e) => {
            if let Err(re) = tx.rollback().await {
                tracing::warn!(error = ?re, "no se pudo deshacer la transacción");
            }
            Err(e)
        }
    }
}
