//! Documentación de la API: `/api/openapi.json` y referencia interactiva en `/docs`.

use axum::Router;
use utoipa::OpenApi;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};
use utoipa_scalar::{Scalar, Servable};

use crate::AppState;

#[derive(OpenApi)]
#[openapi(
    info(title = "Kimeku API", description = "API REST de Kimeku. Autenticación: cookie de sesión (+ X-CSRF-Token) o X-API-Key."),
    modifiers(&SecurityAddon)
)]
pub struct ApiDoc;

struct SecurityAddon;

impl utoipa::Modify for SecurityAddon {
    fn modify(&self, openapi: &mut utoipa::openapi::OpenApi) {
        let components = openapi.components.get_or_insert_with(Default::default);
        components.add_security_scheme(
            "api_key",
            SecurityScheme::ApiKey(ApiKey::Header(ApiKeyValue::new("X-API-Key"))),
        );
        components.add_security_scheme(
            "session",
            SecurityScheme::ApiKey(ApiKey::Cookie(ApiKeyValue::new("kimeku_session"))),
        );
    }
}

pub fn docs_router(mut openapi: utoipa::openapi::OpenApi) -> Router<AppState> {
    openapi.info.version = env!("CARGO_PKG_VERSION").to_string();
    // Las rutas viven bajo /api
    let mut paths = utoipa::openapi::path::Paths::new();
    for (p, item) in std::mem::take(&mut openapi.paths.paths) {
        paths.paths.insert(format!("/api{p}"), item);
    }
    openapi.paths = paths;
    let json = std::sync::Arc::new(openapi.clone());
    Router::new()
        .route(
            "/api/openapi.json",
            axum::routing::get(move || {
                let json = json.clone();
                async move { axum::Json((*json).clone()) }
            }),
        )
        // La referencia interactiva carga su JS desde cdn.jsdelivr.net: CSP propia solo para /docs.
        .merge(Router::<AppState>::from(Scalar::with_url("/docs", openapi)).layer(
            tower_http::set_header::SetResponseHeaderLayer::overriding(
                axum::http::header::CONTENT_SECURITY_POLICY,
                axum::http::HeaderValue::from_static(
                    "default-src 'self'; script-src 'self' 'unsafe-inline' https://cdn.jsdelivr.net; style-src 'self' 'unsafe-inline' https://cdn.jsdelivr.net; font-src 'self' data: https://cdn.jsdelivr.net https://fonts.scalar.com; img-src 'self' data:; connect-src 'self'; frame-ancestors 'none'",
                ),
            ),
        ))
}

/// Especificación OpenAPI completa (rutas con prefijo `/api`), sin base de datos.
/// La usa `kimeku openapi` para que el frontend genere su cliente.
pub fn spec() -> utoipa::openapi::OpenApi {
    let (_, mut openapi) = crate::routes::api_router().split_for_parts();
    openapi.info.version = env!("CARGO_PKG_VERSION").to_string();
    let mut paths = utoipa::openapi::path::Paths::new();
    for (p, item) in std::mem::take(&mut openapi.paths.paths) {
        paths.paths.insert(format!("/api{p}"), item);
    }
    openapi.paths = paths;
    openapi
}
