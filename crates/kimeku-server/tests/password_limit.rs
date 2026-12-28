//! El semáforo global de contraseñas: con todos los huecos ocupados, el login responde
//! 503 con `Retry-After` en vez de encolar cálculos de Argon2 sin límite.
//! Binario aparte: ocupar el semáforo (global del proceso) afectaría a otros tests.
//! Requiere KIMEKU_TEST_DATABASE_URL.

use axum::body::Body;
use axum::http::{Request, header};
use kimeku_server::test_support;
use serde_json::json;
use tower::ServiceExt;

#[tokio::test]
async fn login_returns_503_when_hashing_is_saturated() {
    let Some(ctx) = test_support::setup().await else {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
        return;
    };
    let login = || {
        Request::builder()
            .method("POST")
            .uri("/api/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": "nadie@test.local", "password": "lo-que-sea-123" }).to_string(),
            ))
            .unwrap()
    };
    let n = kimeku_core::password::max_concurrent_hashes();
    let held = kimeku_core::password::hash_semaphore()
        .clone()
        .acquire_many_owned(n as u32)
        .await
        .unwrap();
    let t = std::time::Instant::now();
    let resp = ctx.app.clone().oneshot(login()).await.unwrap();
    assert_eq!(resp.status(), 503);
    assert!(t.elapsed() >= kimeku_core::password::ACQUIRE_TIMEOUT);
    assert!(t.elapsed() < kimeku_core::password::ACQUIRE_TIMEOUT * 3);
    assert_eq!(resp.headers()[header::RETRY_AFTER], "2");
    let body = axum::body::to_bytes(resp.into_body(), 1 << 16)
        .await
        .unwrap();
    let v: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["error"]["code"], "service_unavailable");

    // Liberado: vuelve a verificar (401 por usuario inexistente).
    drop(held);
    let resp = ctx.app.clone().oneshot(login()).await.unwrap();
    assert_eq!(resp.status(), 401);
}
