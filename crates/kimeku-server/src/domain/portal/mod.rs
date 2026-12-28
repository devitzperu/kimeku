//! Portal de clientes: vista mínima de actividades y tiempo real con LISTEN/NOTIFY.
//!
//! - Los cambios de actividades hacen `pg_notify('kimeku_portal', {orgId, clientId, type, id})`
//!   **dentro de la transacción** del cambio ([`notify`]): si la transacción se revierte, no
//!   hay aviso. Funciona con varias instancias porque el aviso pasa por PostgreSQL.
//! - Cada proceso abre **un único** `PgListener` por base de datos, de forma perezosa con el
//!   primer suscriptor, y reparte los avisos con un `tokio::sync::broadcast`. La tarea termina
//!   sola cuando no quedan suscriptores.
//! - El aviso solo lleva ids: el handler SSE filtra por el cliente del usuario y vuelve a
//!   cargar la actividad con autorización antes de enviar nada.

use std::collections::HashMap;
use std::sync::LazyLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sqlx::postgres::PgListener;
use sqlx::{PgConnection, PgPool};
use tokio::sync::{Mutex, broadcast};
use utoipa::ToSchema;

use crate::domain::todos::ts::Ts;

pub const CHANNEL: &str = "kimeku_portal";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PortalEventKind {
    #[serde(rename = "todo:upsert")]
    Upsert,
    #[serde(rename = "todo:delete")]
    Delete,
}

/// Carga útil del aviso en la BD (solo ids).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortalNotification {
    pub org_id: String,
    pub client_id: String,
    #[serde(rename = "type")]
    pub kind: PortalEventKind,
    pub id: String,
}

#[derive(Debug, Clone)]
pub enum PortalSignal {
    Event(PortalNotification),
    /// Se perdió la conexión de escucha: los clientes deben recargar la lista.
    Resync,
}

/// Publica un aviso para el portal. Usar dentro de la transacción del cambio.
pub async fn notify(
    conn: &mut PgConnection,
    org_id: &str,
    client_id: &str,
    kind: PortalEventKind,
    todo_id: &str,
) -> sqlx::Result<()> {
    let payload = serde_json::to_string(&PortalNotification {
        org_id: org_id.to_string(),
        client_id: client_id.to_string(),
        kind,
        id: todo_id.to_string(),
    })
    .expect("serializable");
    sqlx::query("SELECT pg_notify($1, $2)")
        .bind(CHANNEL)
        .bind(payload)
        .execute(conn)
        .await?;
    Ok(())
}

/// Avisos según la visibilidad antes y después de un cambio (`None` = no visible para nadie).
/// - Si deja de ser visible para un cliente: `todo:delete` a ese cliente.
/// - Si es visible (nuevo o igual) y cambió: `todo:upsert` al cliente actual.
pub async fn notify_visibility_change(
    conn: &mut PgConnection,
    org_id: &str,
    todo_id: &str,
    before: Option<&str>,
    after: Option<&str>,
) -> sqlx::Result<()> {
    if let Some(prev) = before
        && Some(prev) != after
    {
        notify(conn, org_id, prev, PortalEventKind::Delete, todo_id).await?;
    }
    if let Some(next) = after {
        notify(conn, org_id, next, PortalEventKind::Upsert, todo_id).await?;
    }
    Ok(())
}

struct HubEntry {
    tx: broadcast::Sender<PortalSignal>,
    task: tokio::task::JoinHandle<()>,
}

static HUBS: LazyLock<Mutex<HashMap<String, HubEntry>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

fn pool_key(pool: &PgPool) -> String {
    let o = pool.connect_options();
    format!(
        "{}@{}:{}/{}",
        o.get_username(),
        o.get_host(),
        o.get_port(),
        o.get_database().unwrap_or_default()
    )
}

/// Suscribe al canal del portal. El `LISTEN` ya está activo al volver: no se pierden
/// avisos posteriores a esta llamada.
pub async fn subscribe(pool: &PgPool) -> anyhow::Result<broadcast::Receiver<PortalSignal>> {
    let key = pool_key(pool);
    let mut hubs = HUBS.lock().await;
    if let Some(e) = hubs.get(&key)
        && !e.task.is_finished()
    {
        return Ok(e.tx.subscribe());
    }
    let mut listener = PgListener::connect_with(pool).await?;
    listener.listen(CHANNEL).await?;
    let (tx, rx) = broadcast::channel(256);
    let task = tokio::spawn(run_listener(key.clone(), listener, tx.clone()));
    hubs.insert(key, HubEntry { tx, task });
    Ok(rx)
}

async fn run_listener(key: String, mut listener: PgListener, tx: broadcast::Sender<PortalSignal>) {
    tracing::debug!("portal: escucha iniciada");
    loop {
        tokio::select! {
            r = listener.try_recv() => match r {
                Ok(Some(n)) => match serde_json::from_str::<PortalNotification>(n.payload()) {
                    Ok(p) => { let _ = tx.send(PortalSignal::Event(p)); }
                    Err(_) => tracing::warn!("portal: aviso con formato inválido ignorado"),
                },
                Ok(None) => {
                    tracing::warn!("portal: conexión de escucha perdida; reconectada");
                    let _ = tx.send(PortalSignal::Resync);
                }
                Err(e) => {
                    tracing::warn!(error = %e, "portal: error en la escucha");
                    let _ = tx.send(PortalSignal::Resync);
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            },
            _ = tokio::time::sleep(Duration::from_secs(30)) => {}
        }
        if tx.receiver_count() == 0 {
            let mut hubs = HUBS.lock().await;
            if tx.receiver_count() == 0 {
                if hubs.get(&key).is_some_and(|e| e.tx.same_channel(&tx)) {
                    hubs.remove(&key);
                }
                tracing::debug!("portal: sin suscriptores, escucha detenida");
                return;
            }
        }
    }
}

/// Vista de una actividad para el portal (campos mínimos).
#[derive(Debug, Clone, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct PortalTodo {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
    /// PENDING | IN_PROGRESS | COMPLETED | CANCELLED
    pub status: String,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub due_at: Option<Ts>,
    #[schema(value_type = Option<String>, format = DateTime)]
    pub completed_at: Option<Ts>,
    pub process_title: Option<String>,
    pub area_names: Vec<String>,
    #[serde(skip)]
    #[sqlx(default)]
    pub owner_id: String,
}

/// SELECT común de la vista del portal. `$1` = org, `$2` = cliente.
const PORTAL_SELECT: &str = "SELECT t.id, t.title, t.description, t.status, t.due_at, t.completed_at,
        p.title AS process_title,
        ARRAY(
            SELECT DISTINCT a.name FROM areas a
            WHERE a.org_id = t.org_id AND (
                a.id IN (SELECT am.area_id FROM area_members am WHERE am.user_id = t.owner_id)
                OR a.id IN (SELECT pa.area_id FROM process_areas pa WHERE pa.process_id = t.process_id)
            )
            ORDER BY a.name
        ) AS area_names,
        t.owner_id
     FROM todos t
     LEFT JOIN processes p ON p.id = t.process_id AND p.org_id = t.org_id
     WHERE t.org_id = $1 AND t.client_id = $2 AND t.visible_to_client";

/// Carga una actividad visible para el cliente (o `None`).
pub async fn load_todo(
    pool: &PgPool,
    org_id: &str,
    client_id: &str,
    todo_id: &str,
) -> sqlx::Result<Option<PortalTodo>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{PORTAL_SELECT} AND t.id = $3"
    )))
    .bind(org_id)
    .bind(client_id)
    .bind(todo_id)
    .fetch_optional(pool)
    .await
}

/// Lista de actividades visibles para el cliente: no canceladas y (vencen entre hace 7 días y
/// dentro de 30, o se completaron en los últimos 30, o siguen abiertas sin fecha).
pub async fn list_todos(
    pool: &PgPool,
    org_id: &str,
    client_id: &str,
) -> sqlx::Result<Vec<PortalTodo>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "{PORTAL_SELECT}
           AND t.status <> 'CANCELLED'
           AND (
             t.due_at BETWEEN now() - interval '7 days' AND now() + interval '30 days'
             OR t.completed_at >= now() - interval '30 days'
             OR (t.due_at IS NULL AND t.status IN ('PENDING', 'IN_PROGRESS'))
           )
         ORDER BY CASE t.status WHEN 'IN_PROGRESS' THEN 0 WHEN 'PENDING' THEN 1 ELSE 2 END,
                  t.due_at ASC NULLS LAST, t.completed_at DESC NULLS LAST, t.id
         LIMIT 500"
    )))
    .bind(org_id)
    .bind(client_id)
    .fetch_all(pool)
    .await
}
