//! Portal de clientes (rol `CLIENT`): actividades marcadas como visibles para su cliente,
//! procesos compartidos y actualizaciones en tiempo real por SSE.
//!
//! Los usuarios internos reciben 403. Toda consulta filtra por `org_id` y por el
//! `client_id` del usuario en el propio SQL, y cada fila pasa además por `can`.

use std::time::Duration;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::header;
use axum::response::IntoResponse;
use axum::response::sse::{Event, KeepAlive, Sse};
use kimeku_authz::{Action, Kind, Principal, Resource, Role, can};
use serde::Serialize;
use serde_json::json;
use tokio::sync::broadcast::error::RecvError;
use utoipa::ToSchema;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::auth::Auth;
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

/// Actualizaciones en tiempo real (Server-Sent Events).
///
/// Eventos: `ready` (al conectar), `todo:upsert` (`{type, todo}`), `todo:delete` (`{type, id}`),
/// `resync` (recargar la lista) y `ping` cada 15 s.
#[utoipa::path(get, path = "/portal/stream", tag = "portal",
    responses((status = 200, description = "text/event-stream", content_type = "text/event-stream"), (status = 401, body = ErrorBody), (status = 403, body = ErrorBody)),
    security(("session" = []), ("api_key" = [])))]
async fn stream(State(state): State<AppState>, Auth(p): Auth) -> AppResult<impl IntoResponse> {
    let client_id = client_of(&p)?;
    let rx = portal::subscribe(&state.pool).await?;
    let ready = Event::default().event("ready").data(r#"{"ok":true}"#);
    let s = futures::stream::unfold(
        (Some(ready), rx, state, p, client_id),
        |(first, mut rx, state, p, client_id)| async move {
            if let Some(ev) = first {
                return Some((
                    Ok::<_, std::convert::Infallible>(ev),
                    (None, rx, state, p, client_id),
                ));
            }
            loop {
                let signal = match rx.recv().await {
                    Ok(s) => s,
                    Err(RecvError::Lagged(_)) => PortalSignal::Resync,
                    Err(RecvError::Closed) => return None,
                };
                if let Some(ev) = event_for(&state, &p, &client_id, signal).await {
                    return Some((Ok(ev), (None, rx, state, p, client_id)));
                }
            }
        },
    );
    let sse: Sse<_> = Sse::new(s).keep_alive(
        KeepAlive::new()
            .interval(Duration::from_secs(15))
            .event(Event::default().event("ping").data("{}")),
    );
    Ok((
        [
            (header::CACHE_CONTROL, "no-store, no-transform"),
            (header::HeaderName::from_static("x-accel-buffering"), "no"),
        ],
        sse,
    ))
}
