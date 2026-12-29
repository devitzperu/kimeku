//! Alarmas de actividades por Web Push (cada 60 s, una sola instancia a la vez).
//!
//! 1. Se leen sin bloqueos las alarmas vencidas (`alarm_at <= now()`,
//!    `alarm_sent_at IS NULL`, `PENDING`, dueño activo e interno; hasta 200) y se calcula la
//!    siguiente alarma de las recurrentes. Después, en una transacción corta, se bloquean con
//!    `FOR UPDATE SKIP LOCKED` las que no cambiaron, se marcan como enviadas (o se adelantan a
//!    la siguiente ocurrencia) y se registra la trazabilidad.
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
                let r = send(vapid, &endpoint, &p256dh, &auth, &payload, any_endpoint).await;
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

/// Alarma candidata leída sin bloqueos.
#[derive(sqlx::FromRow)]
struct Candidate {
    id: String,
    org_id: String,
    owner_id: String,
    title: String,
    description: Option<String>,
    due_at: Option<Ts>,
    alarm_at: Option<Ts>,
    rrule: Option<String>,
    rrule_until: Option<Ts>,
    root_due_at: Option<Ts>,
    root_created_at: Ts,
}

/// Dueños que pueden recibir avisos: activos e internos (nunca `CLIENT`).
const ACTIVE_OWNER: &str = "u.disabled_at IS NULL AND u.role <> 'CLIENT'";

/// Reclama las alarmas vencidas y las marca.
///
/// 1. Sin bloqueos: lee las candidatas y calcula la siguiente alarma de las recurrentes
///    (CPU con límite de tiempo, fuera del runtime async).
/// 2. Transacción corta: bloquea (`SKIP LOCKED`) solo las que siguen igual que al leerlas y
///    las marca; las que cambiaron entretanto quedan para la pasada siguiente.
async fn claim(state: &AppState) -> anyhow::Result<Vec<Due>> {
    let candidates: Vec<Candidate> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, t.org_id, t.owner_id, t.title, t.description, t.due_at, t.alarm_at,
                t.rrule, t.rrule_until,
                COALESCE(r.due_at, CASE WHEN r.id IS NULL THEN t.due_at END) AS root_due_at,
                COALESCE(r.created_at, t.created_at) AS root_created_at
         FROM todos t
         JOIN users u ON u.id = t.owner_id AND u.org_id = t.org_id
         LEFT JOIN todos r ON r.id = COALESCE(t.parent_todo_id, t.id) AND r.org_id = t.org_id
         WHERE t.alarm_at <= now() AND t.alarm_sent_at IS NULL AND t.status = 'PENDING'
           AND {ACTIVE_OWNER}
         ORDER BY t.alarm_at
         LIMIT $1"
    )))
    .bind(BATCH)
    .fetch_all(&state.pool)
    .await?;
    if candidates.is_empty() {
        return Ok(Vec::new());
    }

    // Recurrente: la alarma pasa a la siguiente ocurrencia con la misma antelación.
    let now = Ts::now();
    let mut planned: Vec<(Candidate, Option<Ts>)> = Vec::with_capacity(candidates.len());
    for c in candidates {
        let mut next_alarm = None;
        if let Some(rule) = &c.rrule {
            let lead = match (c.due_at, c.alarm_at) {
                (Some(d), Some(a)) => d.0.duration_since(a.0),
                _ => jiff::SignedDuration::ZERO,
            };
            let after = now.0.checked_add(lead).unwrap_or(now.0);
            next_alarm = recurrence::next_occurrence_after_bounded(
                rule,
                c.root_due_at.map(|d| d.0),
                c.root_created_at.0,
                c.rrule_until.map(|u| u.0),
                after,
            )
            .await
            .and_then(|occ| occ.checked_sub(lead).ok())
            .map(Ts);
        }
        planned.push((c, next_alarm));
    }

    let mut tx = state.pool.begin().await?;
    match mark(&mut tx, planned).await {
        Ok(out) => {
            tx.commit().await?;
            Ok(out)
        }
        Err(e) => {
            if let Err(re) = tx.rollback().await {
                tracing::warn!(error = ?re, "alarmas: no se pudo deshacer la transacción");
            }
            Err(e)
        }
    }
}

async fn mark(
    tx: &mut sqlx::PgConnection,
    planned: Vec<(Candidate, Option<Ts>)>,
) -> anyhow::Result<Vec<Due>> {
    let ids: Vec<String> = planned.iter().map(|(c, _)| c.id.clone()).collect();
    #[allow(clippy::type_complexity)]
    let locked: Vec<(
        String,
        Option<Ts>,
        Option<Ts>,
        Option<String>,
        Option<Ts>,
        Option<Ts>,
    )> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT t.id, t.due_at, t.alarm_at, t.rrule, t.rrule_until,
                COALESCE(r.due_at, CASE WHEN r.id IS NULL THEN t.due_at END)
         FROM todos t
         JOIN users u ON u.id = t.owner_id AND u.org_id = t.org_id
         LEFT JOIN todos r ON r.id = COALESCE(t.parent_todo_id, t.id) AND r.org_id = t.org_id
         WHERE t.id = ANY($1)
           AND t.alarm_at <= now() AND t.alarm_sent_at IS NULL AND t.status = 'PENDING'
           AND {ACTIVE_OWNER}
         FOR UPDATE OF t SKIP LOCKED"
    )))
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await?;

    let mut out = Vec::with_capacity(locked.len());
    for (c, next_alarm) in planned {
        // Solo las que siguen bloqueadas por nosotros y sin cambios desde el cálculo.
        let unchanged = locked
            .iter()
            .any(|(id, due, alarm, rule, until, root_due)| {
                *id == c.id
                    && *due == c.due_at
                    && *alarm == c.alarm_at
                    && *rule == c.rrule
                    && *until == c.rrule_until
                    && *root_due == c.root_due_at
            });
        if !unchanged {
            continue;
        }
        match next_alarm {
            Some(next) => {
                sqlx::query("UPDATE todos SET alarm_at = $2, alarm_sent_at = NULL WHERE id = $1")
                    .bind(&c.id)
                    .bind(next)
                    .execute(&mut *tx)
                    .await?;
            }
            None => {
                sqlx::query("UPDATE todos SET alarm_sent_at = now() WHERE id = $1")
                    .bind(&c.id)
                    .execute(&mut *tx)
                    .await?;
            }
        }
        activity::record_system(
            &mut *tx,
            &c.org_id,
            Entry {
                entity_type: "todo",
                entity_id: &c.id,
                action: "alarm_sent",
                before: Some(json!({ "alarmAt": c.alarm_at })),
                after: Some(json!({ "nextAlarmAt": next_alarm })),
                reason: None,
            },
        )
        .await?;
        let subs: Vec<(String, String, String)> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
            "SELECT s.endpoint, s.p256dh, s.auth FROM push_subscriptions s
             JOIN users u ON u.id = s.user_id
             WHERE s.user_id = $1 AND {ACTIVE_OWNER}
             ORDER BY s.last_seen_at DESC LIMIT 20"
        )))
        .bind(&c.owner_id)
        .fetch_all(&mut *tx)
        .await?;
        out.push(Due {
            todo_id: c.id,
            title: c.title,
            description: c.description,
            subs,
        });
    }
    Ok(out)
}

enum SendOutcome {
    Sent,
    Gone,
    Failed,
}

async fn send(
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
    // Cliente propio sin redirecciones (no se usa `state.http`).
    let resp = webpush::push_client()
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
