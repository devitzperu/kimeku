//! Portal de clientes (rol `CLIENT`): actividades marcadas como visibles para su cliente,
//! procesos compartidos y actualizaciones en tiempo real por SSE.
//!
//! Los usuarios internos reciben 403. Toda consulta filtra por `org_id` y por el
//! `client_id` del usuario en el propio SQL, y cada fila pasa además por `can`.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, header};
use axum::response::IntoResponse;
use axum::response::sse::{Event, Sse};
use kimeku_authz::{Action, Kind, Principal, Resource, Role, can};
use serde::Serialize;
use serde_json::json;
use tokio::sync::broadcast;
use tokio::sync::broadcast::error::RecvError;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::auth::{self, Auth, api_key, session};
use crate::domain::portal::{self, PortalEventKind, PortalSignal, PortalTodo};
use crate::error::ErrorBody;
use crate::{AppError, AppResult, AppState};

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_todos))
        .routes(routes!(get_todo))
        .routes(routes!(list_processes))
        .routes(routes!(stream))
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct PortalProcess {
    pub id: String,
    pub title: String,
    pub description: Option<String>,
}

/// Solo `CLIENT` con cliente asignado. Devuelve el `client_id`.
fn client_of(p: &Principal) -> AppResult<String> {
    if p.role != Role::Client {
        return Err(AppError::Forbidden);
    }
    can(
        p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Todo,
        },
    )?;
    p.client_id.clone().ok_or(AppError::Forbidden)
}

fn todo_readable(p: &Principal, client_id: &str, t: &PortalTodo) -> bool {
    can(
        p,
        Action::Read,
        &Resource::Todo {
            org_id: p.org_id.clone(),
            owner_id: t.owner_id.clone(),
            visible_to_client: true,
            client_id: Some(client_id.to_string()),
            owner_is_subordinate: false,
        },
    )
    .is_ok()
}

/// Actividades visibles para mi cliente (ventana: vencen entre hace 7 días y dentro de 30,
/// completadas en los últimos 30 días, o abiertas sin fecha).
#[utoipa::path(get, path = "/portal/todos", tag = "portal",
    responses((status = 200, body = Vec<PortalTodo>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn list_todos(
    State(state): State<AppState>,
    Auth(p): Auth,
) -> AppResult<Json<Vec<PortalTodo>>> {
    let client_id = client_of(&p)?;
    let rows = portal::list_todos(&state.pool, &p.org_id, &client_id).await?;
    Ok(Json(
        rows.into_iter()
            .filter(|t| todo_readable(&p, &client_id, t))
            .collect(),
    ))
}

/// Una actividad visible para mi cliente.
#[utoipa::path(get, path = "/portal/todos/{id}", tag = "portal", params(("id" = String, Path)),
    responses((status = 200, body = PortalTodo), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn get_todo(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<PortalTodo>> {
    let client_id = client_of(&p)?;
    if id.len() > 64 {
        return Err(AppError::NotFound);
    }
    let t = portal::load_todo(&state.pool, &p.org_id, &client_id, &id)
        .await?
        .filter(|t| todo_readable(&p, &client_id, t))
        .ok_or(AppError::NotFound)?;
    Ok(Json(t))
}

/// Procesos compartidos con mi cliente.
#[utoipa::path(get, path = "/portal/processes", tag = "portal",
    responses((status = 200, body = Vec<PortalProcess>), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn list_processes(
    State(state): State<AppState>,
    Auth(p): Auth,
) -> AppResult<Json<Vec<PortalProcess>>> {
    let client_id = client_of(&p)?;
    can(
        &p,
        Action::Read,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Process,
        },
    )?;
    let rows: Vec<PortalProcess> = sqlx::query_as(
        "SELECT p.id, p.title, p.description FROM processes p
         JOIN process_clients pc ON pc.process_id = p.id
         WHERE p.org_id = $1 AND pc.client_id = $2
         ORDER BY p.title, p.id
         LIMIT 500",
    )
    .bind(&p.org_id)
    .bind(&client_id)
    .fetch_all(&state.pool)
    .await?;
    Ok(Json(rows))
}

/// Construye el evento SSE para un aviso, recargando la actividad con autorización.
async fn event_for(
    state: &AppState,
    p: &Principal,
    client_id: &str,
    signal: PortalSignal,
) -> Option<Event> {
    match signal {
        PortalSignal::Resync => Some(Event::default().event("resync").data("{}")),
        PortalSignal::Event(n) => {
            if n.org_id != p.org_id || n.client_id != client_id || n.id.len() > 64 {
                return None;
            }
            let delete = || {
                Event::default()
                    .event("todo:delete")
                    .data(json!({ "type": "todo:delete", "id": n.id }).to_string())
            };
            match n.kind {
                PortalEventKind::Delete => Some(delete()),
                PortalEventKind::Upsert => {
                    match portal::load_todo(&state.pool, &p.org_id, client_id, &n.id).await {
                        Ok(Some(t)) if todo_readable(p, client_id, &t) => Some(
                            Event::default()
                                .event("todo:upsert")
                                .data(json!({ "type": "todo:upsert", "todo": t }).to_string()),
                        ),
                        // Ya no es visible para este cliente.
                        Ok(_) => Some(delete()),
                        Err(e) => {
                            tracing::warn!(error = %e, "portal: no se pudo cargar la actividad");
                            None
                        }
                    }
                }
            }
        }
    }
}

/// Intervalo de `ping` (y de revalidación del usuario) en el SSE.
pub const STREAM_PING: Duration = Duration::from_secs(15);
/// Vida máxima de una conexión SSE (el navegador reconecta solo).
pub const STREAM_MAX_LIFETIME: Duration = Duration::from_secs(3600);
/// Conexiones SSE simultáneas por usuario (por instancia).
pub const MAX_STREAMS_PER_USER: usize = 5;

static OPEN_STREAMS: LazyLock<Mutex<HashMap<String, usize>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Plaza ocupada en [`OPEN_STREAMS`]; se libera al cerrarse el stream.
struct StreamSlot(String);

impl StreamSlot {
    fn acquire(user_id: &str) -> Option<Self> {
        let mut open = OPEN_STREAMS.lock().unwrap_or_else(|e| e.into_inner());
        let n = open.entry(user_id.to_string()).or_insert(0);
        if *n >= MAX_STREAMS_PER_USER {
            return None;
        }
        *n += 1;
        Some(StreamSlot(user_id.to_string()))
    }
}

impl Drop for StreamSlot {
    fn drop(&mut self) {
        let mut open = OPEN_STREAMS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = open.get_mut(&self.0) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                open.remove(&self.0);
            }
        }
    }
}

/// Credencial con la que se abrió el stream (para revalidarla mientras dura).
enum Credential {
    Session(String),
    ApiKey(String),
    Unknown,
}

/// Misma precedencia que la autenticación: API key y, si no, cookie de sesión.
fn credential_of(headers: &HeaderMap) -> Credential {
    let key = headers
        .get(auth::API_KEY_HEADER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .or_else(|| {
            headers
                .get(header::AUTHORIZATION)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.strip_prefix("Bearer "))
                .filter(|t| api_key::looks_like_api_key(t))
                .map(str::to_owned)
        });
    if let Some(k) = key {
        return Credential::ApiKey(k);
    }
    let jar = axum_extra::extract::cookie::CookieJar::from_headers(headers);
    match jar.get(auth::SESSION_COOKIE) {
        Some(c) => Credential::Session(c.value().to_owned()),
        None => Credential::Unknown,
    }
}

/// ¿Sigue siendo válido quien abrió el stream? Sesión vigente (o API key), usuario activo,
/// todavía `CLIENT` y del mismo cliente. Ante un error de BD, no (se cierra el stream).
async fn still_valid(state: &AppState, cred: &Credential, original: &Principal) -> bool {
    let current = match cred {
        Credential::Session(token) => session::lookup(state, token)
            .await
            .ok()
            .flatten()
            .map(|(p, _)| p),
        Credential::ApiKey(k) => api_key::verify(&state.pool, k).await.ok().flatten(),
        Credential::Unknown => auth::load_principal(&state.pool, &original.user_id, None, None)
            .await
            .ok()
            .flatten(),
    };
    current.is_some_and(|c| {
        c.user_id == original.user_id
            && c.org_id == original.org_id
            && c.role == Role::Client
            && c.client_id.is_some()
            && c.client_id == original.client_id
    })
}

struct StreamState {
    first: Option<Event>,
    rx: broadcast::Receiver<PortalSignal>,
    state: AppState,
    p: Principal,
    client_id: String,
    cred: Credential,
    deadline: tokio::time::Instant,
    ping: tokio::time::Interval,
    _slot: StreamSlot,
}

/// Siguiente evento del stream, o `None` para cerrarlo.
async fn next_stream_event(st: &mut StreamState) -> Option<Event> {
    if let Some(ev) = st.first.take() {
        return Some(ev);
    }
    loop {
        tokio::select! {
            _ = tokio::time::sleep_until(st.deadline) => return None,
            _ = st.ping.tick() => {
                if !still_valid(&st.state, &st.cred, &st.p).await {
                    return None;
                }
                return Some(Event::default().event("ping").data("{}"));
            }
            r = st.rx.recv() => {
                let signal = match r {
                    Ok(s) => s,
                    Err(RecvError::Lagged(_)) => PortalSignal::Resync,
                    Err(RecvError::Closed) => return None,
                };
                if !still_valid(&st.state, &st.cred, &st.p).await {
                    return None;
                }
                if let Some(ev) = event_for(&st.state, &st.p, &st.client_id, signal).await {
                    return Some(ev);
                }
            }
        }
    }
}

/// Actualizaciones en tiempo real (Server-Sent Events).
///
/// Eventos: `ready` (al conectar), `todo:upsert` (`{type, todo}`), `todo:delete` (`{type, id}`),
/// `resync` (recargar la lista) y `ping` cada 15 s.
///
/// En cada evento y en cada `ping` se revalida al usuario (sesión vigente, activo, `CLIENT` y
/// mismo cliente); si ya no lo es, el stream termina. Dura como mucho 1 h y cada usuario
/// puede tener como mucho 5 abiertos (429).
#[utoipa::path(get, path = "/portal/stream", tag = "portal",
    responses((status = 200, description = "text/event-stream", content_type = "text/event-stream"), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody), (status = 429, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn stream(
    State(state): State<AppState>,
    Auth(p): Auth,
    headers: HeaderMap,
) -> AppResult<impl IntoResponse> {
    let client_id = client_of(&p)?;
    let slot = StreamSlot::acquire(&p.user_id).ok_or(AppError::TooManyRequests)?;
    let rx = portal::subscribe(&state.pool).await?;
    let now = tokio::time::Instant::now();
    let mut ping = tokio::time::interval_at(now + STREAM_PING, STREAM_PING);
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let st = StreamState {
        first: Some(Event::default().event("ready").data(r#"{"ok":true}"#)),
        rx,
        state,
        cred: credential_of(&headers),
        p,
        client_id,
        deadline: now + STREAM_MAX_LIFETIME,
        ping,
        _slot: slot,
    };
    let s = futures::stream::unfold(st, |mut st| async move {
        let ev = next_stream_event(&mut st).await?;
        Some((Ok::<_, std::convert::Infallible>(ev), st))
    });
    Ok((
        [
            (header::CACHE_CONTROL, "no-store, no-transform"),
            (header::HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        Sse::new(s),
    ))
}
