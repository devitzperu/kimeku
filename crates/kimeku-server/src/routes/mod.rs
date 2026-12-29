//! API REST. Cada módulo expone `router()` y es dueño de sus rutas.
//! Convención: rutas en plural bajo `/api`, JSON, autorización con `kimeku_authz::can` en cada handler.

pub mod activity;
pub mod api_keys;
pub mod areas;
pub mod auth;
pub mod bitacora;
pub mod clients;
pub mod files;
pub mod flows;
pub mod health;
pub mod historial;
pub mod integrations;
pub mod org_nodes;
pub mod portal;
pub mod processes;
pub mod push;
pub mod search;
pub mod tags;
pub mod todos;
pub mod users;
pub mod webhooks;

use utoipa_axum::router::OpenApiRouter;

use crate::AppState;

pub fn api_router() -> OpenApiRouter<AppState> {
    OpenApiRouter::with_openapi(<crate::openapi::ApiDoc as utoipa::OpenApi>::openapi())
        .merge(health::router())
        .merge(auth::router())
        .merge(users::router())
        .merge(api_keys::router())
        .merge(processes::router())
        .merge(areas::router())
        .merge(clients::router())
        .merge(tags::router())
        .merge(org_nodes::router())
        .merge(bitacora::router())
        .merge(historial::router())
        .merge(files::router())
        .merge(todos::router())
        .merge(push::router())
        .merge(portal::router())
        .merge(search::router())
        .merge(flows::router())
        .merge(webhooks::router())
        .merge(integrations::router())
        .merge(activity::router())
}
