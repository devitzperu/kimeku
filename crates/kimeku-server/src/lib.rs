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
use tower_http::trace::TraceLayer;

pub use error::{AppError, AppResult};
pub use state::AppState;

/// Construye la aplicación completa (API + docs + frontend).
pub fn app(state: AppState) -> Router {
    let (api, openapi) = routes::api_router().split_for_parts();
    let router = Router::new()
        .nest("/api", api)
        .merge(openapi::docs_router(openapi))
        .with_state(state.clone())
        .merge(web::router())
        .layer(tower_http::limit::RequestBodyLimitLayer::new(
            (state.config.max_upload_mb as usize + 1) * 1024 * 1024,
        ))
        .layer(TraceLayer::new_for_http());
    web::with_security_headers(router)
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
