//! Documentación de la API: `/api/openapi.json` y referencia interactiva en `/docs`
//! (desactivables con `enable_docs = false`).
//!
//! La referencia es Scalar (`@scalar/api-reference`, MIT) **servida desde el propio
//! binario** (`assets/scalar/`, ver `SOURCE.txt`): sin JS de terceros desde una CDN y sin
//! scripts en línea, así que `/docs` cumple la misma CSP que el resto (`script-src 'self'`).

use axum::Router;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse, Response};
use utoipa::OpenApi;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, SecurityScheme};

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

/// Bundle de Scalar (sin modificar) y el script que lo inicializa.
static SCALAR_JS: &[u8] = include_bytes!("../assets/scalar/standalone.js");
static SCALAR_INIT_JS: &[u8] = include_bytes!("../assets/scalar/init.js");

const DOCS_HTML: &str = r#"<!doctype html>
<html lang="es">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Kimeku API</title>
</head>
<body>
<div id="app"></div>
<script src="/docs/scalar.js"></script>
<script src="/docs/init.js"></script>
</body>
</html>
"#;

fn js(body: &'static [u8]) -> Response {
    (
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/javascript; charset=utf-8"),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
        ],
        body,
    )
        .into_response()
}

pub fn docs_router(mut openapi: utoipa::openapi::OpenApi) -> Router<AppState> {
    openapi.info.version = env!("CARGO_PKG_VERSION").to_string();
    // Las rutas viven bajo /api
    let mut paths = utoipa::openapi::path::Paths::new();
    for (p, item) in std::mem::take(&mut openapi.paths.paths) {
        paths.paths.insert(format!("/api{p}"), item);
    }
    openapi.paths = paths;
    let json = std::sync::Arc::new(openapi);
    Router::new()
        .route(
            "/api/openapi.json",
            axum::routing::get(move || {
                let json = json.clone();
                async move { axum::Json((*json).clone()) }
            }),
        )
        .route(
            "/docs",
            axum::routing::get(|| async {
                (
                    [(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"))],
                    axum::response::Html(DOCS_HTML),
                )
            }),
        )
        .route(
            "/docs/scalar.js",
            axum::routing::get(|| async { js(SCALAR_JS) }),
        )
        .route(
            "/docs/init.js",
            axum::routing::get(|| async { js(SCALAR_INIT_JS) }),
        )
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
