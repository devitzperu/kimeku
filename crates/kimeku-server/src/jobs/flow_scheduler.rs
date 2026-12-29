//! Planificador de disparadores cron de flows (cada 30 s, una sola instancia a la vez).
//!
//! En cada pasada:
//! 1. Lee (sin bloqueos) los disparadores vencidos (`next_run_at <= now`) de flows activos.
//! 2. Por cada uno, en una transacción corta: bloquea el flow (`FOR SHARE`, el mismo orden
//!    que al guardar) y la fila del disparador (`FOR UPDATE`), vuelve a comprobar que sigue
//!    vencido y el flow activo, y encola **como mucho una** ejecución:
//!    la última ocurrencia `<= now` si no tiene más de [`MAX_CATCH_UP`] (las ocurrencias
//!    perdidas más antiguas se saltan: tras una caída larga se recupera una sola, la más
//!    reciente, y solo si es de la última hora). Después adelanta `next_run_at` a la próxima
//!    ocurrencia posterior a `now`.
//! 3. El índice único `(flow_id, cron_trigger_key, scheduled_for)` garantiza que una
//!    ocurrencia no se encola dos veces aunque corran dos planificadores a la vez.
//!
//! La ejecución se encola con la versión actual del flow (instantánea en `flow_versions`) y
//! `triggered_by = 'cron'`; su trazabilidad es una sola entrada `created` del sistema en la
//! ejecución (no se registra nada en el flow por cada ocurrencia). Los límites de concurrencia
//! por organización los aplica el worker al reclamar (`engine::claim`).

use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use serde_json::json;

use crate::AppState;
use crate::activity::{self, Entry};
use crate::domain::flows::cron;
use crate::domain::flows::store::{self, Lock, finish_tx};

/// Clave del lock asesor de esta tarea.
pub const LOCK_KEY: i64 = 0x6b69_6d65_6b75_0f05;
const JOB_NAME: &str = "flow_scheduler";
const INTERVAL: Duration = Duration::from_secs(30);
/// Antigüedad máxima de una ocurrencia perdida que todavía se recupera.
pub const MAX_CATCH_UP: SignedDuration = SignedDuration::from_hours(1);
const BATCH: i64 = 200;

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(INTERVAL);
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            if let Err(e) = run_locked(&state.pool, Timestamp::now()).await {
                tracing::warn!(error = %e, "planificador de flows: error en la ejecución");
            }
        }
    });
}

/// Resultado de una pasada.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SchedulerStats {
    /// Disparadores vencidos procesados.
    pub due: usize,
    /// Ejecuciones encoladas.
    pub enqueued: usize,
    /// Ocurrencias saltadas por antiguas (más de [`MAX_CATCH_UP`]).
    pub skipped: usize,
}

/// Una pasada con el lock asesor. `None` si otra instancia lo tenía.
pub async fn run_locked(
    pool: &sqlx::PgPool,
    now: Timestamp,
) -> anyhow::Result<Option<SchedulerStats>> {
    let mut stats = None;
    let got = super::with_advisory_lock(pool, LOCK_KEY, async |conn: &mut sqlx::PgConnection| {
        let result = run_once(pool, now).await;
        let (status, error) = match &result {
            Ok(_) => ("ok", None),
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
        stats = Some(result?);
        Ok(())
    })
    .await?;
    Ok(if got { stats } else { None })
}

/// Una pasada sin lock asesor (la corrección no depende de él: ver el módulo).
pub async fn run_once(pool: &sqlx::PgPool, now: Timestamp) -> anyhow::Result<SchedulerStats> {
    let now_s = cron::rfc3339(now);
    let due: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT ct.flow_id, ct.org_id, ct.trigger_key
           FROM flow_cron_triggers ct
           JOIN flow_definitions f ON f.id = ct.flow_id
          WHERE f.active AND ct.next_run_at <= $1::timestamptz
          ORDER BY ct.next_run_at
          LIMIT $2",
    )
    .bind(&now_s)
    .bind(BATCH)
    .fetch_all(pool)
    .await?;
    let mut stats = SchedulerStats::default();
    for (flow_id, org_id, key) in due {
        match process(pool, &flow_id, &org_id, &key, now).await {
            Ok(Outcome::Enqueued) => {
                stats.due += 1;
                stats.enqueued += 1;
            }
            Ok(Outcome::Skipped) => {
                stats.due += 1;
                stats.skipped += 1;
            }
            Ok(Outcome::Gone) => {}
            Err(e) => tracing::warn!(error = ?e, flow_id, "planificador de flows: disparador"),
        }
    }
    Ok(stats)
}

enum Outcome {
    Enqueued,
    Skipped,
    /// Ya no estaba vencido (otra pasada lo procesó), o el flow se desactivó o borró.
    Gone,
}

async fn process(
    pool: &sqlx::PgPool,
    flow_id: &str,
    org_id: &str,
    key: &str,
    now: Timestamp,
) -> anyhow::Result<Outcome> {
    let mut tx = pool.begin().await?;
    let r: anyhow::Result<Outcome> = async {
        let Some(flow) = store::load_flow(&mut tx, org_id, flow_id, Lock::Share).await? else {
            return Ok(Outcome::Gone);
        };
        if !flow.active {
            return Ok(Outcome::Gone);
        }
        let row: Option<(String, String, Option<String>)> = sqlx::query_as(concat!(
            "SELECT expression, timezone, ",
            crate::domain::flows::ts!("next_run_at"),
            " FROM flow_cron_triggers WHERE flow_id = $1 AND trigger_key = $2 FOR UPDATE"
        ))
        .bind(flow_id)
        .bind(key)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((expression, timezone, Some(next_run_at))) = row else {
            return Ok(Outcome::Gone);
        };
        let next_run_at: Timestamp = next_run_at.parse()?;
        if next_run_at > now {
            return Ok(Outcome::Gone);
        }
        let schedule = match cron::parse(&expression, &timezone) {
            Ok(s) => s,
            Err(e) => {
                // Solo si la base de zonas horarias cambió: se deja de programar.
                tracing::warn!(flow_id, error = %e, "disparador cron no válido; se desprograma");
                sqlx::query(
                    "UPDATE flow_cron_triggers SET next_run_at = NULL WHERE flow_id = $1 AND trigger_key = $2",
                )
                .bind(flow_id)
                .bind(key)
                .execute(&mut *tx)
                .await?;
                return Ok(Outcome::Skipped);
            }
        };
        // Última ocurrencia vencida: recupera una sola y solo si es reciente.
        let slot = schedule
            .latest_at_or_before(now)
            .filter(|s| *s >= next_run_at && now.duration_since(*s) <= MAX_CATCH_UP);
        let mut outcome = Outcome::Skipped;
        if let Some(slot) = slot
            && let Some(exec_id) = store::enqueue_cron(&mut tx, &flow, &schedule, slot).await?
        {
            activity::record_system(
                &mut tx,
                &flow.org_id,
                Entry {
                    entity_type: "flow_execution",
                    entity_id: &exec_id,
                    action: "created",
                    before: None,
                    after: Some(json!({
                        "flowId": flow.id, "flowVersion": flow.version, "triggeredBy": "cron",
                        "trigger": "cron", "scheduledFor": cron::rfc3339(slot),
                        "expression": schedule.expression, "timezone": schedule.timezone,
                    })),
                    reason: None,
                },
            )
            .await?;
            outcome = Outcome::Enqueued;
        }
        let next = schedule.next_after(now).map(cron::rfc3339);
        sqlx::query(
            "UPDATE flow_cron_triggers
                SET next_run_at = $3::timestamptz,
                    last_scheduled_for = CASE WHEN $4 THEN $5::timestamptz ELSE last_scheduled_for END
              WHERE flow_id = $1 AND trigger_key = $2",
        )
        .bind(flow_id)
        .bind(key)
        .bind(next)
        .bind(matches!(outcome, Outcome::Enqueued))
        .bind(slot.map(cron::rfc3339))
        .execute(&mut *tx)
        .await?;
        Ok(outcome)
    }
    .await;
    finish_tx(tx, r).await
}
