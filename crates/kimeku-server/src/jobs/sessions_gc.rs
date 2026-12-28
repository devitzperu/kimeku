//! Limpieza horaria de credenciales caducadas:
//! - sesiones expiradas o revocadas hace más de 7 días,
//! - invitaciones caducadas (no aceptadas) y aceptadas hace más de 7 días,
//! - tokens de un solo uso caducados o usados.
//!
//! Con varias instancias, solo una la ejecuta a la vez (`with_advisory_lock`).

use std::time::Duration;

use crate::AppState;

/// Clave del lock asesor de esta tarea ("kimeku" + 0x01).
pub const LOCK_KEY: i64 = 0x6b69_6d65_6b75_0002; // distinto del de alarms
const JOB_NAME: &str = "sessions_gc";
const INTERVAL: Duration = Duration::from_secs(60 * 60);

/// Filas borradas en una pasada.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GcStats {
    pub sessions: u64,
    pub invitations: u64,
    pub one_time_tokens: u64,
}

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        // Pequeño retraso inicial para no competir con el arranque.
        tokio::time::sleep(Duration::from_secs(30)).await;
        let mut tick = tokio::time::interval(INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            match run_once(&state.pool).await {
                Ok(Some(stats)) => tracing::debug!(?stats, "limpieza de sesiones"),
                Ok(None) => tracing::debug!("limpieza de sesiones: otra instancia tiene el lock"),
                Err(e) => tracing::warn!(error = %e, "limpieza de sesiones falló"),
            }
        }
    });
}

/// Ejecuta una pasada. `Ok(None)` si otra instancia tiene el lock.
pub async fn run_once(pool: &sqlx::PgPool) -> anyhow::Result<Option<GcStats>> {
    let mut stats = GcStats::default();
    let got = super::with_advisory_lock(pool, LOCK_KEY, async |conn: &mut sqlx::PgConnection| {
        let result = gc(conn, &mut stats).await;
        let (status, error) = match &result {
            Ok(()) => ("ok", None),
            Err(e) => ("error", Some(e.to_string())),
        };
        sqlx::query(
            "INSERT INTO scheduler_runs (job_name, last_run_at, last_status, last_error)
             VALUES ($1, now(), $2, $3)
             ON CONFLICT (job_name) DO UPDATE
               SET last_run_at = now(), last_status = $2, last_error = $3",
        )
        .bind(JOB_NAME)
        .bind(status)
        .bind(error)
        .execute(&mut *conn)
        .await?;
        result
    })
    .await?;
    Ok(got.then_some(stats))
}

async fn gc(conn: &mut sqlx::PgConnection, stats: &mut GcStats) -> anyhow::Result<()> {
    stats.sessions = sqlx::query(
        "DELETE FROM sessions
         WHERE expires_at < now() - interval '7 days'
            OR revoked_at < now() - interval '7 days'",
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    stats.invitations = sqlx::query(
        "DELETE FROM invitations
         WHERE (accepted_at IS NULL AND expires_at < now())
            OR accepted_at < now() - interval '7 days'",
    )
    .execute(&mut *conn)
    .await?
    .rows_affected();
    stats.one_time_tokens =
        sqlx::query("DELETE FROM one_time_tokens WHERE expires_at < now() OR used_at IS NOT NULL")
            .execute(&mut *conn)
            .await?
            .rows_affected();
    Ok(())
}
