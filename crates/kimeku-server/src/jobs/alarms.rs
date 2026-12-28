//! Alarmas de actividades por Web Push (cada 60 s, una sola instancia a la vez).
//!
//! 1. En una transacción corta se reclaman las alarmas vencidas
//!    (`alarm_at <= now()`, `alarm_sent_at IS NULL`, `PENDING`) con
//!    `FOR UPDATE SKIP LOCKED LIMIT 200`, se marcan como enviadas (o, si son recurrentes, se
//!    adelantan a la siguiente ocurrencia) y se registra la trazabilidad.
//! 2. Fuera de la transacción se envían los avisos a las suscripciones del dueño
//!    (entrega "como mucho una vez": una caída a mitad no repite avisos).
//! 3. Las suscripciones que responden 404/410 se borran.
//!
//! Sin VAPID configurado la tarea no hace nada (se avisa una vez en el log) y no marca nada.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures::StreamExt;
use serde_json::json;

use crate::AppState;
use crate::activity::{self, Entry};
use crate::domain::todos::recurrence;
use crate::domain::todos::ts::Ts;
use crate::domain::todos::webpush::{self, VapidKeys};

/// Clave del lock asesor de esta tarea.
pub const LOCK_KEY: i64 = 0x6b69_6d65_6b75_0001; // "kimeku" + 1
const BATCH: i64 = 200;
const BODY_MAX: usize = 200;
/// Tiempo de vida del aviso en el servicio de push (segundos).
const PUSH_TTL: &str = "3600";

static WARNED_NO_VAPID: AtomicBool = AtomicBool::new(false);

pub fn spawn(state: AppState) {
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(Duration::from_secs(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tick.tick().await;
            let pool = state.pool.clone();
            let st = state.clone();
            let r = super::with_advisory_lock(&pool, LOCK_KEY, async move |_conn| {
                run_once(&st).await.map(|_| ())
            })
            .await;
            if let Err(e) = r {
                tracing::warn!(error = %e, "alarmas: error en la ejecución");
            }
        }
    });
}

/// Resultado de una pasada.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct AlarmStats {
    pub scanned: usize,
    pub sent: usize,
    pub failed: usize,
    pub pruned: usize,
}

/// Una pasada de la tarea (destinos limitados a servicios de push conocidos).
pub async fn run_once(state: &AppState) -> anyhow::Result<AlarmStats> {
    run(state, false).await
}

/// Igual que [`run_once`] pero sin la lista de hosts permitidos (para tests con un servidor local).
#[cfg(feature = "test-support")]
pub async fn run_once_any_endpoint(state: &AppState) -> anyhow::Result<AlarmStats> {
    run(state, true).await
}

struct Due {
    todo_id: String,
    title: String,
    description: Option<String>,
    subs: Vec<(String, String, String)>,
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max - 1).collect();
    out.push('…');
    out
}

async fn run(state: &AppState, any_endpoint: bool) -> anyhow::Result<AlarmStats> {
    let vapid = match webpush::vapid_from_config(&state.config) {
        Some(Ok(v)) => v,
        Some(Err(e)) => {
            if !WARNED_NO_VAPID.swap(true, Ordering::Relaxed) {
                tracing::warn!(error = %e, "alarmas: claves VAPID no válidas; Web Push desactivado");
            }
            return Ok(AlarmStats::default());
        }
        None => {
            if !WARNED_NO_VAPID.swap(true, Ordering::Relaxed) {
                tracing::info!(
                    "alarmas: VAPID no configurado (KIMEKU_VAPID_*); Web Push desactivado"
                );
            }
            return Ok(AlarmStats::default());
        }
    };

    let due = claim(state).await?;
    let mut stats = AlarmStats {
        scanned: due.len(),
        ..Default::default()
    };

    let mut jobs = Vec::new();
    for d in &due {
        let body = d
            .description
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| truncate_chars(s, BODY_MAX))
            .unwrap_or_else(|| "Recordatorio".to_string());
        let payload = json!({
            "title": truncate_chars(&d.title, 200),
            "body": body,
            "todoId": d.todo_id,
        })
        .to_string();
        for (endpoint, p256dh, auth) in &d.subs {
            jobs.push((
                endpoint.clone(),
                p256dh.clone(),
                auth.clone(),
                payload.clone(),
            ));
        }
    }

    let results: Vec<(String, SendOutcome)> = futures::stream::iter(jobs)
        .map(|(endpoint, p256dh, auth, payload)| {
            let vapid = &vapid;
            async move {
                let r = send(
                    state,
                    vapid,
                    &endpoint,
                    &p256dh,
                    &auth,
                    &payload,
                    any_endpoint,
                )
                .await;
                (endpoint, r)
            }
        })
        .buffer_unordered(8)
        .collect()
        .await;

    for (endpoint, outcome) in results {
        match outcome {
            SendOutcome::Sent => stats.sent += 1,
            SendOutcome::Gone => {
                sqlx::query("DELETE FROM push_subscriptions WHERE endpoint = $1")
                    .bind(&endpoint)
                    .execute(&state.pool)
                    .await?;
                stats.pruned += 1;
            }
            SendOutcome::Failed => stats.failed += 1,
        }
    }
    if stats.scanned > 0 {
        tracing::info!(
            scanned = stats.scanned,
            sent = stats.sent,
            failed = stats.failed,
            pruned = stats.pruned,
            "alarmas enviadas"
        );
    }
    Ok(stats)
}

/// Reclama las alarmas vencidas y las marca (transacción corta).
async fn claim(state: &AppState) -> anyhow::Result<Vec<Due>> {
    let mut tx = state.pool.begin().await?;
    #[allow(clippy::type_complexity)]
    let rows: Vec<(
        String,
        String,
        String,
        String,
        Option<String>,
        Option<Ts>,
        Option<Ts>,
        Option<String>,
        Option<Ts>,
        Option<String>,
        Ts,
    )> = sqlx::query_as(
        "SELECT t.id, t.org_id, t.owner_id, t.title, t.description, t.due_at, t.alarm_at,
                t.rrule, t.rrule_until, t.parent_todo_id, t.created_at
         FROM todos t
         WHERE t.alarm_at <= now() AND t.alarm_sent_at IS NULL AND t.status = 'PENDING'
         ORDER BY t.alarm_at
         LIMIT $1
         FOR UPDATE OF t SKIP LOCKED",
    )
    .bind(BATCH)
    .fetch_all(&mut *tx)
    .await?;

    let now = Ts::now();
    let mut out = Vec::with_capacity(rows.len());
    for (
        id,
        org_id,
        owner_id,
        title,
        description,
        due_at,
        alarm_at,
        rrule,
        until,
        parent,
        created_at,
    ) in rows
    {
        // Recurrente: la alarma pasa a la siguiente ocurrencia con la misma antelación.
        let mut next_alarm = None;
        if let Some(rule) = &rrule {
            let (dtstart, anchor) = match &parent {
                Some(root) => sqlx::query_as::<_, (Option<Ts>, Ts)>(
                    "SELECT due_at, created_at FROM todos WHERE id = $1 AND org_id = $2",
                )
                .bind(root)
                .bind(&org_id)
                .fetch_optional(&mut *tx)
                .await?
                .unwrap_or((due_at, created_at)),
                None => (due_at, created_at),
            };
            let lead = match (due_at, alarm_at) {
                (Some(d), Some(a)) => d.0.duration_since(a.0),
                _ => jiff::SignedDuration::ZERO,
            };
            let after = now.0.checked_add(lead).unwrap_or(now.0);
            next_alarm = recurrence::next_occurrence_after(
                rule,
                dtstart.map(|d| d.0),
                anchor.0,
                until.map(|u| u.0),
                after,
            )
            .and_then(|occ| occ.checked_sub(lead).ok())
            .map(Ts);
        }
        match next_alarm {
            Some(next) => {
                sqlx::query("UPDATE todos SET alarm_at = $2, alarm_sent_at = NULL WHERE id = $1")
                    .bind(&id)
                    .bind(next)
                    .execute(&mut *tx)
                    .await?;
            }
            None => {
                sqlx::query("UPDATE todos SET alarm_sent_at = now() WHERE id = $1")
                    .bind(&id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        activity::record_system(
            &mut tx,
            &org_id,
            Entry {
                entity_type: "todo",
                entity_id: &id,
                action: "alarm_sent",
                before: Some(json!({ "alarmAt": alarm_at })),
                after: Some(json!({ "nextAlarmAt": next_alarm })),
                reason: None,
            },
        )
        .await?;
        let subs: Vec<(String, String, String)> = sqlx::query_as(
            "SELECT endpoint, p256dh, auth FROM push_subscriptions WHERE user_id = $1 ORDER BY last_seen_at DESC LIMIT 20",
        )
        .bind(&owner_id)
        .fetch_all(&mut *tx)
        .await?;
        out.push(Due {
            todo_id: id,
            title,
            description,
            subs,
        });
    }
    tx.commit().await?;
    Ok(out)
}

enum SendOutcome {
    Sent,
    Gone,
    Failed,
}

async fn send(
    state: &AppState,
    vapid: &VapidKeys,
    endpoint: &str,
    p256dh: &str,
    auth: &str,
    payload: &str,
    any_endpoint: bool,
) -> SendOutcome {
    let url = if any_endpoint {
        url::Url::parse(endpoint).ok()
    } else {
        webpush::validate_endpoint(endpoint).ok()
    };
    let Some(url) = url else {
        // Endpoint fuera de la lista permitida (p. ej. guardado antes de la validación): se descarta.
        return SendOutcome::Gone;
    };
    let (Ok(ua_public), Ok(auth)) = (webpush::parse_p256dh(p256dh), webpush::parse_auth(auth))
    else {
        return SendOutcome::Gone;
    };
    let Ok(body) = webpush::encrypt(payload.as_bytes(), &ua_public, &auth) else {
        return SendOutcome::Failed;
    };
    let Ok(authorization) = vapid.authorization(&url, jiff::Timestamp::now().as_second()) else {
        return SendOutcome::Gone;
    };
    let resp = state
        .http
        .post(url)
        .header("Authorization", authorization)
        .header("Content-Encoding", "aes128gcm")
        .header("Content-Type", "application/octet-stream")
        .header("TTL", PUSH_TTL)
        .header("Urgency", "high")
        .body(body)
        .timeout(Duration::from_secs(10))
        .send()
        .await;
    match resp {
        Ok(r) if r.status().is_success() => SendOutcome::Sent,
        Ok(r) if r.status().as_u16() == 404 || r.status().as_u16() == 410 => SendOutcome::Gone,
        Ok(r) => {
            tracing::warn!(status = %r.status(), "alarmas: el servicio de push rechazó el aviso");
            SendOutcome::Failed
        }
        Err(e) => {
            tracing::warn!(error = %e.without_url(), "alarmas: no se pudo contactar el servicio de push");
            SendOutcome::Failed
        }
    }
}
