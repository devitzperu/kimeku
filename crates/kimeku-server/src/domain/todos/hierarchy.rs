//! Organigrama (`org_nodes`): superiores y subordinados de un usuario.
//! Los CTE recursivos usan `UNION` (no `UNION ALL`) para terminar aunque hubiera un ciclo.

use sqlx::PgConnection;

/// Usuarios por debajo de `root_user_id` en el organigrama (sin incluirlo).
pub async fn subordinate_user_ids(
    conn: &mut PgConnection,
    org_id: &str,
    root_user_id: &str,
) -> sqlx::Result<Vec<String>> {
    sqlx::query_scalar(
        "WITH RECURSIVE tree(id) AS (
             SELECT id FROM org_nodes WHERE org_id = $1 AND user_id = $2
             UNION
             SELECT n.id FROM org_nodes n JOIN tree t ON n.parent_id = t.id WHERE n.org_id = $1
         )
         SELECT DISTINCT n.user_id FROM org_nodes n JOIN tree t ON n.id = t.id
         WHERE n.user_id IS NOT NULL AND n.user_id <> $2",
    )
    .bind(org_id)
    .bind(root_user_id)
    .fetch_all(conn)
    .await
}

/// `true` si `ancestor` está por encima de `descendant` en el organigrama (nunca para sí mismo).
pub async fn is_ancestor(
    conn: &mut PgConnection,
    org_id: &str,
    ancestor: &str,
    descendant: &str,
) -> sqlx::Result<bool> {
    if ancestor == descendant {
        return Ok(false);
    }
    sqlx::query_scalar(
        "WITH RECURSIVE up(parent_id) AS (
             SELECT parent_id FROM org_nodes WHERE org_id = $1 AND user_id = $3
             UNION
             SELECT n.parent_id FROM org_nodes n JOIN up ON n.id = up.parent_id WHERE n.org_id = $1
         )
         SELECT EXISTS (
             SELECT 1 FROM up JOIN org_nodes a ON a.id = up.parent_id
             WHERE a.org_id = $1 AND a.user_id = $2
         )",
    )
    .bind(org_id)
    .bind(ancestor)
    .bind(descendant)
    .fetch_one(conn)
    .await
}
