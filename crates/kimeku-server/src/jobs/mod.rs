//! Tareas programadas. Cada una usa `pg_try_advisory_lock` para que, con varias
//! instancias, solo una la ejecute a la vez.

pub mod alarms;
pub mod files_gc;
pub mod flow_worker;
pub mod sessions_gc;

use crate::AppState;

pub fn spawn_all(state: AppState) {
    alarms::spawn(state.clone());
    files_gc::spawn(state.clone());
    flow_worker::spawn(state.clone());
    sessions_gc::spawn(state.clone());
}

/// Ejecuta `f` solo si se obtiene el lock asesor `key` (no bloquea si otra instancia lo tiene).
/// El lock se libera siempre al terminar, falle o no la tarea.
pub async fn with_advisory_lock<F>(pool: &sqlx::PgPool, key: i64, f: F) -> anyhow::Result<bool>
where
    F: AsyncFnOnce(&mut sqlx::PgConnection) -> anyhow::Result<()>,
{
    let mut conn = pool.acquire().await?;
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(key)
        .fetch_one(&mut *conn)
        .await?;
    if !got {
        return Ok(false);
    }
    let result = f(&mut conn).await;
    if sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(key)
        .execute(&mut *conn)
        .await
        .is_err()
    {
        // Si no se pudo liberar, se cierra la conexión (el servidor libera el lock).
        let _ = conn.detach();
    }
    result.map(|_| true)
}
