//! Tareas programadas. Cada una usa `pg_try_advisory_lock` para que, con varias
//! instancias, solo una la ejecute a la vez.

pub mod alarms;
pub mod files_gc;
pub mod flow_scheduler;
pub mod flow_worker;
pub mod sessions_gc;

use crate::AppState;

pub fn spawn_all(state: AppState) {
    alarms::spawn(state.clone());
    files_gc::spawn(state.clone());
    flow_scheduler::spawn(state.clone());
    flow_worker::spawn(state.clone());
    sessions_gc::spawn(state.clone());
}

/// Ejecuta `f` solo si se obtiene el lock asesor `key` (no bloquea si otra instancia lo tiene).
/// El lock se libera siempre al terminar, falle o no la tarea.
///
/// Si `f` entra en pánico, el pánico se captura (se registra y se devuelve como error, para
/// que el bucle de la tarea siga vivo) y la conexión se **cierra** en lugar de devolverse al
/// pool: puede haber quedado a medias y, sobre todo, sigue teniendo el lock asesor (que es
/// de sesión). Al cerrarla, PostgreSQL libera el lock. Igual si falla el `unlock`.
pub async fn with_advisory_lock<F>(pool: &sqlx::PgPool, key: i64, f: F) -> anyhow::Result<bool>
where
    F: AsyncFnOnce(&mut sqlx::PgConnection) -> anyhow::Result<()>,
{
    use futures::FutureExt;

    let mut conn = pool.acquire().await?;
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(key)
        .fetch_one(&mut *conn)
        .await?;
    if !got {
        return Ok(false);
    }
    let outcome = std::panic::AssertUnwindSafe(f(&mut conn))
        .catch_unwind()
        .await;
    let result = match outcome {
        Ok(r) => r,
        Err(panic) => {
            let msg = panic
                .downcast_ref::<&str>()
                .map(|s| (*s).to_owned())
                .or_else(|| panic.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "(sin mensaje)".into());
            tracing::error!(lock_key = key, panic = %msg, "pánico en tarea programada");
            // Liberar el lock de forma síncrona antes de cerrar: el cierre de la conexión
            // también lo libera, pero el servidor lo hace después de que el cliente ya
            // volvió, y otra ejecución podría encontrarlo tomado.
            let _ = sqlx::query("SELECT pg_advisory_unlock_all()")
                .execute(&mut *conn)
                .await;
            close_detached(conn).await;
            return Err(anyhow::anyhow!("pánico en tarea programada: {msg}"));
        }
    };
    if sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(key)
        .execute(&mut *conn)
        .await
        .is_err()
    {
        // Si no se pudo liberar, se cierra la conexión (el servidor libera el lock).
        close_detached(conn).await;
    }
    result.map(|_| true)
}

/// Saca la conexión del pool y la cierra (libera los locks de sesión).
async fn close_detached(conn: sqlx::pool::PoolConnection<sqlx::Postgres>) {
    use sqlx::Connection;
    let raw = conn.detach();
    if raw.close().await.is_err() {
        // Si el cierre ordenado falla, el socket se cierra igualmente al soltarla.
        tracing::warn!("no se pudo cerrar de forma ordenada la conexión de la tarea");
    }
}
