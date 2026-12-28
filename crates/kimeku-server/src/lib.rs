//! Servidor HTTP de Kimeku.
//!
//! Estructura (cada módulo de `routes` y `jobs` es independiente):
//! - [`state`]: estado compartido ([`AppState`]).
//! - [`error`]: [`AppError`] → respuestas JSON uniformes.
//! - [`auth`]: extractores [`auth::Auth`] / [`auth::MaybeAuth`] (sesión con CSRF o API key).
//! - [`activity`]: registro de trazabilidad (`activity_log`).
//! - [`routes`]: API REST bajo `/api` (documentada con OpenAPI).
//! - [`jobs`]: tareas programadas (alarmas, limpieza, cola de flows).
//! - [`web`]: frontend embebido (SPA) y cabeceras de seguridad.

pub mod activity;
pub mod attachments;
pub mod auth;
pub mod domain;
pub mod error;
pub mod jobs;
pub mod openapi;
pub mod routes;
pub mod state;
pub mod web;

#[cfg(feature = "test-support")]
pub mod test_support;

use std::net::SocketAddr;

use axum::Router;
use axum::extract::{MatchedPath, Request};
use tower_http::trace::TraceLayer;

pub use error::{AppError, AppResult};
pub use state::AppState;

/// Construye la aplicación completa (API + docs + frontend).
pub fn app(state: AppState) -> Router {
    let (api, openapi) = routes::api_router().split_for_parts();
    let mut router = Router::new().nest("/api", api);
    if state.config.enable_docs {
        router = router.merge(openapi::docs_router(openapi));
    }
    let router = router
        .with_state(state.clone())
        .merge(web::router())
        .layer(tower_http::limit::RequestBodyLimitLayer::new(
            (state.config.max_upload_mb as usize + 1) * 1024 * 1024,
        ))
        .layer(TraceLayer::new_for_http().make_span_with(request_span));
    web::with_security_headers(router, &state.config)
}

/// Span de cada petición: método y **plantilla** de la ruta (`/api/auth/invitations/{token}`),
/// nunca la URI real, para que tokens de invitación, ids o consultas no lleguen al log.
fn request_span(req: &Request) -> tracing::Span {
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str)
        .unwrap_or("<fallback>");
    tracing::info_span!("request", method = %req.method(), route = %route)
}

/// Arranca el servidor y las tareas programadas. Termina con Ctrl+C / SIGTERM.
pub async fn serve(state: AppState) -> anyhow::Result<()> {
    let addr: SocketAddr = format!("{}:{}", state.config.host, state.config.port).parse()?;
    if !state.config.disable_scheduler {
        jobs::spawn_all(state.clone());
    }
    let listener = tokio::net::TcpListener::bind(addr).await?;
    tracing::info!(%addr, public_url = %state.config.public_url, "Kimeku escuchando");
    axum::serve(
        listener,
        app(state).into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await?;
    Ok(())
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let term = async {
        if let Ok(mut s) = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            s.recv().await;
        }
    };
    #[cfg(not(unix))]
    let term = std::future::pending::<()>();
    tokio::select! { _ = ctrl_c => {}, _ = term => {} }
    tracing::info!("apagando Kimeku…");
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use axum::body::Body;
    use axum::routing::get;
    use tower::ServiceExt;

    use super::*;

    /// El span ve la plantilla de la ruta (con rutas anidadas) y nunca el token real.
    #[tokio::test]
    async fn request_span_uses_route_template() {
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let s = seen.clone();
        let app = Router::new()
            .nest(
                "/api",
                Router::new().route("/auth/invitations/{token}", get(|| async { "ok" })),
            )
            .fallback(|| async { "spa" })
            .layer(
                TraceLayer::new_for_http().make_span_with(move |req: &Request| {
                    let route = req
                        .extensions()
                        .get::<MatchedPath>()
                        .map(|m| m.as_str().to_owned())
                        .unwrap_or_else(|| "<fallback>".into());
                    s.lock().unwrap().push(route);
                    request_span(req)
                }),
            );
        for uri in ["/api/auth/invitations/SECRETO", "/invite/SECRETO"] {
            let req = axum::http::Request::get(uri).body(Body::empty()).unwrap();
            app.clone().oneshot(req).await.unwrap();
        }
        let seen = seen.lock().unwrap().clone();
        assert_eq!(seen, vec!["/api/auth/invitations/{token}", "<fallback>"]);
        assert!(seen.iter().all(|r| !r.contains("SECRETO")));
    }
}
