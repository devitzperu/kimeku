//! Trazabilidad: cada cambio relevante queda en `activity_log`.
//! Usar SIEMPRE dentro de la misma transacción que el cambio.

use kimeku_authz::Principal;
use serde_json::Value;
use sqlx::PgConnection;

/// Una entrada de la línea de tiempo.
pub struct Entry<'a> {
    pub entity_type: &'a str,
    pub entity_id: &'a str,
    /// `created` | `updated` | `moved` | `reordered` | `deleted` | `restored` | `downloaded` | ...
    pub action: &'a str,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub reason: Option<&'a str>,
}

/// Registra una entrada hecha por un usuario o API key.
pub async fn record(conn: &mut PgConnection, actor: &Principal, e: Entry<'_>) -> sqlx::Result<()> {
    let kind = if actor.api_key_id.is_some() {
        "api_key"
    } else {
        "user"
    };
    sqlx::query(
        "INSERT INTO activity_log (org_id, entity_type, entity_id, action, actor_id, actor_kind, api_key_id, before, after, reason)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
    )
    .bind(&actor.org_id)
    .bind(e.entity_type)
    .bind(e.entity_id)
    .bind(e.action)
    .bind(&actor.user_id)
    .bind(kind)
    .bind(&actor.api_key_id)
    .bind(e.before)
    .bind(e.after)
    .bind(e.reason)
    .execute(conn)
    .await?;
    Ok(())
}

/// Registra una entrada del sistema (tareas programadas, motor de flows).
pub async fn record_system(
    conn: &mut PgConnection,
    org_id: &str,
    e: Entry<'_>,
) -> sqlx::Result<()> {
    sqlx::query(
        "INSERT INTO activity_log (org_id, entity_type, entity_id, action, actor_kind, before, after, reason)
         VALUES ($1, $2, $3, $4, 'system', $5, $6, $7)",
    )
    .bind(org_id)
    .bind(e.entity_type)
    .bind(e.entity_id)
    .bind(e.action)
    .bind(e.before)
    .bind(e.after)
    .bind(e.reason)
    .execute(conn)
    .await?;
    Ok(())
}
