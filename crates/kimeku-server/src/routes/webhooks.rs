//! Webhooks entrantes públicos (sin sesión).
//!
//! `POST /api/webhooks/flows/{id}` dispara una ejecución del flow:
//! - El token va **solo** en la cabecera `X-Kimeku-Webhook-Token` (nunca en la URL: se
//!   filtra en logs y proxies). Una petición con `?token=` se rechaza (400) sin mirar el flow.
//! - Se compara el SHA-256 del token en tiempo constante.
//! - Flow inexistente, inactivo, sin token configurado o token incorrecto → la **misma**
//!   respuesta 404 (no se revela si el flow existe).
//! - Cuerpo JSON de hasta 1 MiB (vacío = `null`).
//! - Límites en memoria (por instancia): 300 peticiones/min por IP de la conexión (antes de
//!   consultar la BD) y, por flow, 60 disparos válidos/min y 60 intentos fallidos/min. Con
//!   el mapa lleno se descartan las ventanas caducadas y luego la más antigua.
//! - Un id con forma no válida (ni UUID ni cuid) responde 404 sin consultar la BD.

use std::net::IpAddr;
use std::sync::OnceLock;
use std::time::Duration;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, RawQuery, State};
use axum::http::{HeaderMap, StatusCode};
use serde_json::{Value, json};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use super::flows::{ExecutionCreated, MAX_INPUT_BYTES};
use crate::activity::{self, Entry};
use crate::auth::ClientIp;
use crate::domain::flows::limiter::{WindowLimiter, looks_like_id};
use crate::domain::flows::store::{self, Lock, finish_tx};
use crate::{AppError, AppResult, AppState};

pub const TOKEN_HEADER: &str = "x-kimeku-webhook-token";
/// Disparos por minuto y flow.
pub const RATE_LIMIT_PER_MIN: u32 = 60;
/// Peticiones por minuto e IP (todas, válidas o no), antes de mirar la BD.
pub const IP_RATE_LIMIT_PER_MIN: u32 = 300;
const MAX_TRACKED_FLOWS: usize = 10_000;
const MAX_TRACKED_IPS: usize = 10_000;
const MINUTE: Duration = Duration::from_secs(60);

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(trigger_flow))
}

// ───────────────────────── límite de frecuencia ─────────────────────────

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Bucket {
    Accepted,
    Rejected,
}

fn flow_limiter(bucket: Bucket) -> &'static WindowLimiter {
    static ACCEPTED: OnceLock<WindowLimiter> = OnceLock::new();
    static REJECTED: OnceLock<WindowLimiter> = OnceLock::new();
    let cell = match bucket {
        Bucket::Accepted => &ACCEPTED,
        Bucket::Rejected => &REJECTED,
    };
    cell.get_or_init(|| WindowLimiter::new(RATE_LIMIT_PER_MIN, MINUTE, MAX_TRACKED_FLOWS))
}

fn ip_limiter() -> &'static WindowLimiter {
    static L: OnceLock<WindowLimiter> = OnceLock::new();
    L.get_or_init(|| WindowLimiter::new(IP_RATE_LIMIT_PER_MIN, MINUTE, MAX_TRACKED_IPS))
}

/// Cuenta un intento; `false` si se superó el límite del minuto.
fn rate_ok(flow_id: &str, bucket: Bucket) -> bool {
    flow_limiter(bucket).hit(flow_id)
}

/// Límite global por IP (conexión TCP), antes de consultar la BD.
fn ip_ok(ip: Option<IpAddr>) -> bool {
    match ip {
        Some(ip) => ip_limiter().hit(&ip.to_string()),
        // Sin información de conexión (solo en tests): sin límite por IP.
        None => true,
    }
}

/// Limpia el estado del limitador (tests).
#[cfg(feature = "test-support")]
pub fn reset_rate_limit() {
    flow_limiter(Bucket::Accepted).clear();
    flow_limiter(Bucket::Rejected).clear();
    ip_limiter().clear();
}

fn query_has_token(q: Option<&str>) -> bool {
    q.is_some_and(|q| {
        url::form_urlencoded::parse(q.as_bytes()).any(|(k, _)| {
            let k = k.to_ascii_lowercase();
            k == "token" || k.contains("token")
        })
    })
}

#[utoipa::path(
    post, path = "/webhooks/flows/{id}", tag = "webhooks",
    params(
        ("id" = String, Path, description = "Id del flow"),
        ("X-Kimeku-Webhook-Token" = String, Header, description = "Token del webhook"),
    ),
    request_body(content = Option<Object>, description = "JSON (máx. 1 MiB); llega como `input`"),
    responses(
        (status = 202, body = ExecutionCreated),
        (status = 400, description = "Token en la URL o JSON no válido"),
        (status = 404, description = "Flow inexistente, inactivo, sin token o token incorrecto"),
        (status = 413), (status = 429)
    )
)]
async fn trigger_flow(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    body: Body,
) -> AppResult<(StatusCode, Json<ExecutionCreated>)> {
    if query_has_token(query.as_deref()) {
        return Err(AppError::bad_request(
            "el token se envía en la cabecera X-Kimeku-Webhook-Token, nunca en la URL",
        ));
    }
    if !ip_ok(ip) {
        return Err(AppError::TooManyRequests);
    }
    if !looks_like_id(&id) {
        return Err(AppError::NotFound);
    }
    let provided = headers
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let provided_hash = kimeku_core::crypto::sha256(provided.as_bytes());

    // Validación del token antes de leer el cuerpo.
    let row: Option<(String, bool, Option<Vec<u8>>)> = sqlx::query_as(
        "SELECT org_id, active, webhook_token_hash FROM flow_definitions WHERE id = $1",
    )
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;
    // Se compara siempre (con un hash ficticio si no hay flow) para no revelar por tiempo.
    let dummy = [0u8; 32];
    let stored: &[u8] = row
        .as_ref()
        .and_then(|(_, _, h)| h.as_deref())
        .unwrap_or(&dummy);
    let token_ok = kimeku_core::crypto::ct_eq(&provided_hash, stored)
        && !provided.is_empty()
        && row.as_ref().is_some_and(|(_, _, h)| h.is_some());
    let Some((org_id, _, _)) = row.filter(|(_, active, _)| *active && token_ok) else {
        if !rate_ok(&id, Bucket::Rejected) {
            return Err(AppError::TooManyRequests);
        }
        return Err(AppError::NotFound);
    };
    if !rate_ok(&id, Bucket::Accepted) {
        return Err(AppError::TooManyRequests);
    }

    let bytes = axum::body::to_bytes(body, MAX_INPUT_BYTES)
        .await
        .map_err(|_| AppError::PayloadTooLarge)?;
    let input: Value = if bytes.iter().all(u8::is_ascii_whitespace) {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).map_err(|_| AppError::bad_request("JSON no válido"))?
    };

    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        // Se vuelve a comprobar con la fila bloqueada (pudo cambiar el token o desactivarse).
        let flow = store::load_flow(&mut tx, &org_id, &id, Lock::Share)
            .await?
            .ok_or(AppError::NotFound)?;
        let current: (bool, Option<Vec<u8>>) =
            sqlx::query_as("SELECT active, webhook_token_hash FROM flow_definitions WHERE id = $1")
                .bind(&id)
                .fetch_one(&mut *tx)
                .await?;
        let still_ok = current.0
            && current
                .1
                .as_deref()
                .is_some_and(|h| kimeku_core::crypto::ct_eq(&provided_hash, h));
        if !still_ok {
            return Err(AppError::NotFound);
        }
        let exec_id =
            store::enqueue(&mut tx, &state.keyring, &flow, "webhook", None, input).await?;
        activity::record_system(
            &mut tx,
            &org_id,
            Entry {
                entity_type: "flow_execution",
                entity_id: &exec_id,
                action: "created",
                before: None,
                after: Some(json!({
                    "flowId": flow.id, "flowVersion": flow.version, "triggeredBy": "webhook",
                })),
                reason: None,
            },
        )
        .await?;
        Ok((
            StatusCode::ACCEPTED,
            Json(ExecutionCreated {
                execution_id: exec_id,
            }),
        ))
    }
    .await;
    finish_tx(tx, r).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_token_in_query() {
        assert!(query_has_token(Some("token=abc")));
        assert!(query_has_token(Some("a=1&Token=x")));
        assert!(query_has_token(Some("webhook_token=x")));
        assert!(!query_has_token(Some("a=1")));
        assert!(!query_has_token(None));
    }

    #[test]
    fn rate_limit_per_flow() {
        let id = "flow-rate-test";
        for _ in 0..RATE_LIMIT_PER_MIN {
            assert!(rate_ok(id, Bucket::Accepted));
        }
        assert!(!rate_ok(id, Bucket::Accepted));
        assert!(rate_ok(id, Bucket::Rejected));
        assert!(rate_ok("otro", Bucket::Accepted));
    }

    #[test]
    fn rate_limit_per_ip() {
        let ip: IpAddr = "198.51.100.77".parse().unwrap();
        for _ in 0..IP_RATE_LIMIT_PER_MIN {
            assert!(ip_ok(Some(ip)));
        }
        assert!(!ip_ok(Some(ip)));
        assert!(ip_ok(Some("198.51.100.78".parse().unwrap())));
        assert!(ip_ok(None));
    }
}
