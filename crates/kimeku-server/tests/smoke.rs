//! Prueba de humo: el servidor arranca contra una BD real y responde.
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, el test se omite).

use kimeku_server::test_support;

#[tokio::test]
async fn health_ready_and_openapi() {
    let Some(ctx) = test_support::setup().await else {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
        return;
    };
    let (s, v) = ctx.request("GET", "/api/healthz", None, None).await;
    assert_eq!(s, 200, "{v}");
    let (s, _) = ctx.request("GET", "/api/readyz", None, None).await;
    assert_eq!(s, 200);
    let (s, v) = ctx.request("GET", "/api/openapi.json", None, None).await;
    assert_eq!(s, 200);
    assert!(v["paths"]["/api/healthz"].is_object(), "{v}");
}

#[tokio::test]
async fn session_cookie_authenticates_and_csrf_is_enforced() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let u = ctx.user("EDITOR", None).await;
    let (p, info) =
        kimeku_server::auth::session::lookup(&ctx.state, u.cookie.split_once('=').unwrap().1)
            .await
            .unwrap()
            .expect("sesión válida");
    assert_eq!(p.user_id, u.id);
    assert_eq!(info.csrf_token, u.csrf);
    assert!(
        kimeku_server::auth::session::lookup(&ctx.state, "token-falso")
            .await
            .unwrap()
            .is_none()
    );
}
