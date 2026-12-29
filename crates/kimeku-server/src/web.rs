//! Frontend embebido (build de Vite en `web/dist`) y cabeceras de seguridad.
//! Rutas desconocidas que no son `/api/*` devuelven `index.html` (SPA).

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use rust_embed::RustEmbed;
use tower_http::set_header::SetResponseHeaderLayer;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct Assets;

pub fn router() -> Router {
    Router::new().fallback(static_handler)
}

async fn static_handler(uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return StatusCode::NOT_FOUND.into_response();
    }
    if let Some(resp) = serve(path) {
        return resp;
    }
    serve("index.html").unwrap_or_else(|| {
        (StatusCode::OK, axum::response::Html("<!doctype html><title>Kimeku</title><p>Frontend no compilado. Ejecuta: bun run --cwd web build</p>")).into_response()
    })
}

fn serve(path: &str) -> Option<Response> {
    let file = Assets::get(path)?;
    let mime = file.metadata.mimetype();
    // Los assets con hash pueden cachearse para siempre; index.html nunca.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    Response::builder()
        .header(header::CONTENT_TYPE, mime)
        .header(header::CACHE_CONTROL, cache)
        .body(Body::from(file.data.into_owned()))
        .ok()
}

/// Aplica cabeceras de seguridad a todas las respuestas. Con `public_url` https añade
/// `Strict-Transport-Security` (1 año, subdominios incluidos).
pub fn with_security_headers<S: Clone + Send + Sync + 'static>(
    router: Router<S>,
    config: &kimeku_core::Config,
) -> Router<S> {
    let csp = "default-src 'self'; img-src 'self' data: blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; \
               connect-src 'self'; font-src 'self' data:; object-src 'none'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'";
    let h = |name: header::HeaderName, value: &'static str| {
        SetResponseHeaderLayer::if_not_present(name, HeaderValue::from_static(value))
    };
    let router = if config.is_https() {
        router.layer(h(
            header::STRICT_TRANSPORT_SECURITY,
            "max-age=31536000; includeSubDomains",
        ))
    } else {
        router
    };
    router
        .layer(h(header::CONTENT_SECURITY_POLICY, csp))
        .layer(h(header::X_CONTENT_TYPE_OPTIONS, "nosniff"))
        .layer(h(header::X_FRAME_OPTIONS, "DENY"))
        .layer(h(
            header::REFERRER_POLICY,
            "strict-origin-when-cross-origin",
        ))
        .layer(h(
            header::HeaderName::from_static("permissions-policy"),
            "camera=(), microphone=(), geolocation=()",
        ))
}
