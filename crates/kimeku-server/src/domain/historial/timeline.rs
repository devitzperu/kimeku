//! Línea de tiempo de una entidad (entradas de `activity_log`).

use serde::{Deserialize, Serialize};
use sqlx::PgConnection;
use utoipa::{IntoParams, ToSchema};

/// Entrada de la línea de tiempo.
#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
pub struct TimelineEntry {
    pub id: i64,
    pub action: String,
    pub actor_id: Option<String>,
    pub actor_name: Option<String>,
    #[schema(value_type = crate::routes::activity::ActorKind)]
    pub actor_kind: String,
    pub before: Option<serde_json::Value>,
    pub after: Option<serde_json::Value>,
    pub reason: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TimelinePage {
    pub items: Vec<TimelineEntry>,
    /// Pasar como `cursor` para la página siguiente (más antigua). `null` si no hay más.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TimelineQuery {
    /// Máximo de entradas (por defecto 50, máximo 200).
    pub limit: Option<i64>,
    /// `nextCursor` de la página anterior.
    pub cursor: Option<String>,
}

/// Entradas de `entity_type`/`entity_id` en la organización, de la más reciente a la más antigua.
pub async fn fetch(
    conn: &mut PgConnection,
    org_id: &str,
    entity_type: &str,
    entity_id: &str,
    q: &TimelineQuery,
) -> sqlx::Result<TimelinePage> {
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let cursor: Option<i64> = q.cursor.as_deref().and_then(|c| c.parse().ok());
    let mut items: Vec<TimelineEntry> = sqlx::query_as(concat!(
        "SELECT a.id, a.action, a.actor_id, u.name AS actor_name, a.actor_kind, a.before, a.after, a.reason, ",
        ts!("a.created_at"),
        " AS created_at
         FROM activity_log a LEFT JOIN users u ON u.id = a.actor_id
         WHERE a.org_id = $1 AND a.entity_type = $2 AND a.entity_id = $3
           AND ($4::bigint IS NULL OR a.id < $4)
         ORDER BY a.id DESC LIMIT $5"
    ))
    .bind(org_id)
    .bind(entity_type)
    .bind(entity_id)
    .bind(cursor)
    .bind(limit + 1)
    .fetch_all(conn)
    .await?;
    let next_cursor = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|e| e.id.to_string())
    } else {
        None
    };
    Ok(TimelinePage { items, next_cursor })
}
