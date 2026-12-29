//! Worker de la cola de flows.
//!
//! Cada instancia lanza [`CONCURRENCY`] bucles. Cada bucle reclama ejecuciones listas
//! (`FOR UPDATE SKIP LOCKED` + lease, ver `domain::flows::engine`) y las ejecuta; cuando no
//! hay trabajo espera hasta 1,5 s o hasta un `NOTIFY kimeku_flows` (se envía al encolar o
//! al completar una tarea humana). Es seguro con varias instancias: el lease y el fencing
//! garantizan que una ejecución solo avanza en un worker a la vez.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;

use crate::AppState;
use crate::domain::flows::engine::{self, EngineOptions, RunOutcome};
use crate::domain::flows::store::NOTIFY_CHANNEL;

/// Bucles de trabajo por instancia.
pub const CONCURRENCY: usize = 4;
const POLL_INTERVAL: Duration = Duration::from_millis(1_500);

pub fn spawn(state: AppState) {
    spawn_with(state, EngineOptions::default());
}

/// Lanza el worker con opciones explícitas.
pub fn spawn_with(state: AppState, opts: EngineOptions) {
    let wake = Arc::new(Notify::new());
    tokio::spawn(listen(state.clone(), wake.clone()));
    let instance = kimeku_core::ids::new_id();
    for i in 0..CONCURRENCY {
        let state = state.clone();
        let wake = wake.clone();
        let opts = opts.clone();
        let worker_id = format!("{instance}-{i}");
        tokio::spawn(async move {
            loop {
                match run_once(&state, &worker_id, &opts).await {
                    Ok(Some(_)) => continue,
                    Ok(None) => {}
                    Err(e) => tracing::warn!(error = ?e, "worker de flows: error"),
                }
                tokio::select! {
                    _ = wake.notified() => {}
                    _ = tokio::time::sleep(POLL_INTERVAL) => {}
                }
            }
        });
    }
}

/// Escucha `NOTIFY kimeku_flows` y despierta a los bucles. Reintenta si se cae la conexión.
async fn listen(state: AppState, wake: Arc<Notify>) {
    loop {
        match sqlx::postgres::PgListener::connect_with(&state.pool).await {
            Ok(mut l) => {
                if let Err(e) = l.listen(NOTIFY_CHANNEL).await {
                    tracing::warn!(error = ?e, "worker de flows: LISTEN falló");
                } else {
                    while l.recv().await.is_ok() {
                        wake.notify_waiters();
                    }
                }
            }
            Err(e) => tracing::warn!(error = ?e, "worker de flows: no se pudo escuchar"),
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}

/// Reclama y procesa una ejecución. Devuelve su id y cómo terminó, o `None` si no había trabajo.
pub async fn run_once(
    state: &AppState,
    worker_id: &str,
    opts: &EngineOptions,
) -> anyhow::Result<Option<(String, RunOutcome)>> {
    let Some(claimed) = engine::claim(&state.pool, worker_id, opts.lease_secs).await? else {
        return Ok(None);
    };
    let outcome = engine::run(&state.pool, &state.keyring, opts, worker_id, &claimed).await?;
    Ok(Some((claimed.id, outcome)))
}

/// Procesa ejecuciones hasta que no quede ninguna lista (útil en tests).
pub async fn drain(
    state: &AppState,
    worker_id: &str,
    opts: &EngineOptions,
) -> anyhow::Result<Vec<(String, RunOutcome)>> {
    let mut done = Vec::new();
    while let Some(r) = run_once(state, worker_id, opts).await? {
        done.push(r);
        if done.len() > 10_000 {
            break;
        }
    }
    Ok(done)
}
