//! Regresiones de seguridad: límites de intentos (reserva atómica, por cuenta, IPv6 /64,
//! proxies de confianza), invitaciones ligadas a un ADMIN activo, suscripciones push al
//! desactivar, cookie `__Host-` + HSTS con https y `/docs` autoalojado.
//! Requieren KIMEKU_TEST_DATABASE_URL.
//!
//! Los limitadores son globales del proceso: cada test usa IPs y emails propios.

use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::http::{HeaderMap, Request, StatusCode, header};
use kimeku_server::AppState;
use kimeku_server::test_support::{self, TestCtx};
use serde_json::{Value, json};
use tower::ServiceExt;

const PW: &str = "una-clave-segura-123";

macro_rules! ctx {
    () => {
        match test_support::setup().await {
            Some(c) => c,
            None => {
                eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
                return;
            }
        }
    };
}

fn unique_email(tag: &str) -> String {
    format!("{tag}-{}@test.local", kimeku_core::ids::new_id())
}

async fn create_user(ctx: &TestCtx, role: &str, email: &str) -> String {
    sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, password_hash, role)
         VALUES ($1, 'Persona', $2, $3, $4) RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(email)
    .bind(kimeku_core::password::hash_password(PW).unwrap())
    .bind(role)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap()
}

struct Resp {
    status: StatusCode,
    headers: HeaderMap,
    body: Value,
    text: String,
}

/// Petición como si llegara por TCP desde `peer` (con `ConnectInfo`).
async fn send_from(
    app: &axum::Router,
    peer: Option<&str>,
    method: &str,
    uri: &str,
    headers: &[(&str, &str)],
    json: Option<Value>,
) -> Resp {
    let mut b = Request::builder().method(method).uri(uri);
    for (k, v) in headers {
        b = b.header(*k, *v);
    }
    let body = match json {
        Some(v) => {
            b = b.header(header::CONTENT_TYPE, "application/json");
            Body::from(serde_json::to_vec(&v).unwrap())
        }
        None => Body::empty(),
    };
    let mut req = b.body(body).unwrap();
    if let Some(p) = peer {
        let ip: IpAddr = p.parse().unwrap();
        req.extensions_mut()
            .insert(ConnectInfo(SocketAddr::new(ip, 40000)));
    }
    let resp = app.clone().oneshot(req).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), 16 << 20)
        .await
        .unwrap();
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    Resp {
        status,
        headers,
        body,
        text,
    }
}

async fn login_from(app: &axum::Router, peer: &str, email: &str, pw: &str) -> Resp {
    login_via(app, peer, &[], email, pw).await
}

async fn login_via(
    app: &axum::Router,
    peer: &str,
    headers: &[(&str, &str)],
    email: &str,
    pw: &str,
) -> Resp {
    send_from(
        app,
        Some(peer),
        "POST",
        "/api/auth/login",
        headers,
        Some(json!({ "email": email, "password": pw })),
    )
    .await
}

fn app_with(ctx: &TestCtx, edit: impl FnOnce(&mut kimeku_core::Config)) -> axum::Router {
    let mut cfg = (*ctx.state.config).clone();
    edit(&mut cfg);
    let state = AppState {
        config: Arc::new(cfg),
        ..ctx.state.clone()
    };
    kimeku_server::app(state)
}

// ───────────────────────── Límites de intentos ─────────────────────────

#[tokio::test]
async fn parallel_login_attempts_cannot_exceed_the_limit() {
    let ctx = ctx!();
    let email = unique_email("paralelo");
    create_user(&ctx, "VIEWER", &email).await;
    let futs = (0..12).map(|_| login_from(&ctx.app, "198.51.100.10", &email, "mala-clave-000"));
    let results = futures::future::join_all(futs).await;
    let unauthorized = results.iter().filter(|r| r.status == 401).count();
    let limited = results.iter().filter(|r| r.status == 429).count();
    // Antes: las 12 se verificaban (cada una comprobaba antes de que ninguna registrara el fallo).
    assert!(unauthorized <= 5, "{unauthorized} intentos verificados");
    assert_eq!(unauthorized + limited, 12);
    assert_eq!(
        login_from(&ctx.app, "198.51.100.10", &email, PW)
            .await
            .status,
        429
    );
}

#[tokio::test]
async fn account_limit_is_independent_of_ip() {
    let ctx = ctx!();
    let email = unique_email("rotacion");
    create_user(&ctx, "VIEWER", &email).await;
    for i in 0..20 {
        let r = login_from(
            &ctx.app,
            &format!("203.0.113.{}", i + 1),
            &email,
            "mala-000-x",
        )
        .await;
        assert_eq!(r.status, 401, "intento {i}: {}", r.body);
    }
    // IP nueva y contraseña correcta: la cuenta está frenada.
    let r = login_from(&ctx.app, "203.0.113.200", &email, PW).await;
    assert_eq!(r.status, 429, "{}", r.body);
    assert!(r.headers.contains_key(header::RETRY_AFTER));
    // Otra cuenta desde una de esas IPs no se ve afectada.
    let other = unique_email("otra");
    create_user(&ctx, "VIEWER", &other).await;
    assert_eq!(
        login_from(&ctx.app, "203.0.113.1", &other, PW).await.status,
        200
    );
}

#[tokio::test]
async fn ipv6_addresses_share_their_64_bucket() {
    let ctx = ctx!();
    let email = unique_email("v6");
    create_user(&ctx, "VIEWER", &email).await;
    for i in 1..=5 {
        let r = login_from(
            &ctx.app,
            &format!("2001:db8:aa:1::{i:x}"),
            &email,
            "mala-000-x",
        )
        .await;
        assert_eq!(r.status, 401);
    }
    let r = login_from(&ctx.app, "2001:db8:aa:1:ffff::1", &email, PW).await;
    assert_eq!(r.status, 429, "mismo /64");
    let r = login_from(&ctx.app, "2001:db8:aa:2::1", &email, PW).await;
    assert_eq!(r.status, 200, "otro /64: {}", r.body);
}

#[tokio::test]
async fn forwarded_for_only_trusted_from_configured_proxies() {
    let ctx = ctx!();
    let app = app_with(&ctx, |c| c.trusted_proxies = vec!["127.0.0.1/32".into()]);

    // Detrás del proxy: cada cliente tiene su propio contador.
    let email = unique_email("proxy");
    let user_id = create_user(&ctx, "VIEWER", &email).await;
    for _ in 0..5 {
        let r = login_via(
            &app,
            "127.0.0.1",
            &[("x-forwarded-for", "6.6.6.6, 192.0.2.50")],
            &email,
            "mala-000-x",
        )
        .await;
        assert_eq!(r.status, 401);
    }
    let r = login_via(
        &app,
        "127.0.0.1",
        &[("x-forwarded-for", "192.0.2.50")],
        &email,
        PW,
    )
    .await;
    assert_eq!(r.status, 429, "mismo cliente real");
    let r = login_via(
        &app,
        "127.0.0.1",
        &[("x-forwarded-for", "192.0.2.51")],
        &email,
        PW,
    )
    .await;
    assert_eq!(r.status, 200, "otro cliente: {}", r.body);
    let ip: Option<String> = sqlx::query_scalar(
        "SELECT after->>'ip' FROM activity_log WHERE entity_id = $1 AND action = 'login'",
    )
    .bind(&user_id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(ip.as_deref(), Some("192.0.2.51"));

    // Desde una IP que no es proxy de confianza, la cabecera se ignora.
    let email = unique_email("spoof");
    create_user(&ctx, "VIEWER", &email).await;
    for i in 0..5 {
        let xff = format!("10.9.9.{i}");
        let r = login_via(
            &app,
            "192.0.2.77",
            &[("x-forwarded-for", &xff)],
            &email,
            "mala-000-x",
        )
        .await;
        assert_eq!(r.status, 401);
    }
    let r = login_via(
        &app,
        "192.0.2.77",
        &[("x-forwarded-for", "10.9.9.99")],
        &email,
        PW,
    )
    .await;
    assert_eq!(
        r.status, 429,
        "falsificar X-Forwarded-For no da intentos nuevos"
    );
}

// ───────────────────────── Invitaciones ─────────────────────────

async fn invite(ctx: &TestCtx, admin: &test_support::TestUser, email: &str) -> (String, String) {
    let (s, v) = ctx
        .request(
            "POST",
            "/api/users/invitations",
            Some(admin),
            Some(json!({ "email": email, "role": "EDITOR" })),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    (
        v["token"].as_str().unwrap().to_owned(),
        v["invitation"]["id"].as_str().unwrap().to_owned(),
    )
}

async fn invitation_exists(ctx: &TestCtx, id: &str) -> bool {
    sqlx::query_scalar::<_, i64>("SELECT count(*) FROM invitations WHERE id = $1")
        .bind(id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
        == 1
}

async fn revoked_reason(ctx: &TestCtx, invitation_id: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT reason FROM activity_log
         WHERE entity_type = 'invitation' AND entity_id = $1 AND action = 'revoked'",
    )
    .bind(invitation_id)
    .fetch_optional(&ctx.state.pool)
    .await
    .unwrap()
    .flatten()
}

#[tokio::test]
async fn invitation_dies_with_inviter_admin_rights() {
    let ctx = ctx!();
    let boss = ctx.user("ADMIN", None).await;
    let a = ctx.user("ADMIN", None).await;
    let b = ctx.user("ADMIN", None).await;
    let c = ctx.user("ADMIN", None).await;
    let (_, inv_a) = invite(&ctx, &a, &unique_email("a")).await;
    let (_, inv_b) = invite(&ctx, &b, &unique_email("b")).await;
    let (_, inv_c) = invite(&ctx, &c, &unique_email("c")).await;

    // Degradado → sus invitaciones pendientes caen (con trazabilidad).
    let (s, v) = ctx
        .request(
            "PATCH",
            &format!("/api/users/{}", a.id),
            Some(&boss),
            Some(json!({ "role": "EDITOR" })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert!(!invitation_exists(&ctx, &inv_a).await);
    assert_eq!(
        revoked_reason(&ctx, &inv_a).await.as_deref(),
        Some("inviter_demoted")
    );
    // Desactivado
    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/users/{}", b.id),
            Some(&boss),
            Some(json!({ "disabled": true })),
        )
        .await;
    assert_eq!(s, 200);
    assert!(!invitation_exists(&ctx, &inv_b).await);
    assert_eq!(
        revoked_reason(&ctx, &inv_b).await.as_deref(),
        Some("inviter_disabled")
    );
    // Eliminado
    let (s, _) = ctx
        .request("DELETE", &format!("/api/users/{}", c.id), Some(&boss), None)
        .await;
    assert_eq!(s, 204);
    assert!(!invitation_exists(&ctx, &inv_c).await);
    assert_eq!(
        revoked_reason(&ctx, &inv_c).await.as_deref(),
        Some("inviter_deleted")
    );
}

#[tokio::test]
async fn accept_rechecks_inviter_is_active_admin() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let email = unique_email("tarde");
    let (token, _) = invite(&ctx, &admin, &email).await;
    // Cambio por fuera de la API (p. ej. SQL manual): la aceptación lo vuelve a comprobar.
    sqlx::query("UPDATE users SET role = 'VIEWER' WHERE id = $1")
        .bind(&admin.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, _) = ctx
        .request("GET", &format!("/api/auth/invitations/{token}"), None, None)
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/auth/invitations/{token}/accept"),
            None,
            Some(json!({ "name": "Nuevo", "password": PW })),
        )
        .await;
    assert_eq!(s, 404);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users WHERE email = $1::citext")
        .bind(&email)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);

    // Restaurado el rol, vuelve a funcionar.
    sqlx::query("UPDATE users SET role = 'ADMIN' WHERE id = $1")
        .bind(&admin.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/auth/invitations/{token}/accept"),
            None,
            Some(json!({ "name": "Nuevo", "password": PW })),
        )
        .await;
    assert_eq!(s, 201, "{v}");
}

#[tokio::test]
async fn invitation_endpoints_are_rate_limited_per_ip() {
    let ctx = ctx!();
    let bogus = "A".repeat(43);
    for i in 0..30 {
        let r = send_from(
            &ctx.app,
            Some("192.0.2.200"),
            "GET",
            &format!("/api/auth/invitations/{bogus}"),
            &[],
            None,
        )
        .await;
        assert_eq!(r.status, 404, "petición {i}");
    }
    let r = send_from(
        &ctx.app,
        Some("192.0.2.200"),
        "POST",
        &format!("/api/auth/invitations/{bogus}/accept"),
        &[],
        Some(json!({ "name": "X", "password": PW })),
    )
    .await;
    assert_eq!(r.status, 429);
    assert!(r.headers.contains_key(header::RETRY_AFTER));
    // Otra IP sigue pudiendo.
    let r = send_from(
        &ctx.app,
        Some("192.0.2.201"),
        "GET",
        &format!("/api/auth/invitations/{bogus}"),
        &[],
        None,
    )
    .await;
    assert_eq!(r.status, 404);
}

// ───────────────────────── Push al desactivar ─────────────────────────

async fn add_push(ctx: &TestCtx, user_id: &str) {
    sqlx::query(
        "INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth)
         VALUES ($1, $2, 'k', 'a')",
    )
    .bind(user_id)
    .bind(format!(
        "https://push.example/{}",
        kimeku_core::ids::new_id()
    ))
    .execute(&ctx.state.pool)
    .await
    .unwrap();
}

async fn push_count(ctx: &TestCtx, user_id: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM push_subscriptions WHERE user_id = $1")
        .bind(user_id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn disabling_or_demoting_to_client_drops_push_subscriptions() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let u1 = ctx.user("EDITOR", None).await;
    let u2 = ctx.user("EDITOR", None).await;
    let u3 = ctx.user("EDITOR", None).await;
    for u in [&u1, &u2, &u3] {
        add_push(&ctx, &u.id).await;
    }
    let client = ctx.client("ACME").await;

    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/users/{}", u1.id),
            Some(&admin),
            Some(json!({ "disabled": true })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(push_count(&ctx, &u1.id).await, 0);

    let (s, v) = ctx
        .request(
            "PATCH",
            &format!("/api/users/{}", u2.id),
            Some(&admin),
            Some(json!({ "role": "CLIENT", "clientId": client })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(push_count(&ctx, &u2.id).await, 0);

    // Un cambio de nombre no toca nada.
    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/users/{}", u3.id),
            Some(&admin),
            Some(json!({ "name": "Otro nombre" })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(push_count(&ctx, &u3.id).await, 1);
}

// ───────────────────────── Cookies y cabeceras ─────────────────────────

#[tokio::test]
async fn https_uses_host_prefixed_cookie_and_hsts() {
    let ctx = ctx!();
    let app = app_with(&ctx, |c| c.public_url = "https://kimeku.example.com".into());
    let email = unique_email("https");
    create_user(&ctx, "VIEWER", &email).await;
    let r = login_from(&app, "192.0.2.150", &email, PW).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(
        r.headers[header::STRICT_TRANSPORT_SECURITY],
        "max-age=31536000; includeSubDomains"
    );
    let set = r
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .find(|c| c.starts_with("__Host-kimeku_session="))
        .expect("cookie __Host-");
    assert!(set.contains("Secure") && set.contains("Path=/") && set.contains("HttpOnly"));
    assert!(!set.to_ascii_lowercase().contains("domain="), "{set}");
    let pair = set.split(';').next().unwrap().to_owned();
    let token = pair.split_once('=').unwrap().1;

    let me = send_from(
        &app,
        None,
        "GET",
        "/api/auth/me",
        &[("cookie", &pair)],
        None,
    )
    .await;
    assert_eq!(me.status, 200, "{}", me.body);
    // El nombre sin prefijo no se acepta con https.
    let plain = format!("kimeku_session={token}");
    let me = send_from(
        &app,
        None,
        "GET",
        "/api/auth/me",
        &[("cookie", &plain)],
        None,
    )
    .await;
    assert_eq!(me.status, 401);

    // Con http: sin HSTS y cookie sin prefijo.
    let r = send_from(&ctx.app, None, "GET", "/api/healthz", &[], None).await;
    assert!(!r.headers.contains_key(header::STRICT_TRANSPORT_SECURITY));
}

// ───────────────────────── /docs ─────────────────────────

#[tokio::test]
async fn docs_are_self_hosted_without_inline_scripts() {
    let ctx = ctx!();
    let r = send_from(&ctx.app, None, "GET", "/docs", &[], None).await;
    assert_eq!(r.status, 200);
    let csp = r.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    let script_src = csp
        .split(';')
        .map(str::trim)
        .find(|d| d.starts_with("script-src"))
        .unwrap();
    assert_eq!(script_src, "script-src 'self'");
    assert!(!csp.contains("jsdelivr"), "{csp}");
    assert!(!r.text.contains("cdn."), "{}", r.text);
    // Todo <script> carga un archivo propio; ninguno en línea.
    let scripts: Vec<&str> = r
        .text
        .match_indices("<script")
        .map(|(i, _)| &r.text[i..])
        .collect();
    assert!(!scripts.is_empty());
    for s in scripts {
        let tag = &s[..s.find('>').unwrap()];
        assert!(tag.contains("src=\"/docs/"), "{tag}");
        assert!(
            s[tag.len() + 1..].starts_with("</script>"),
            "script en línea"
        );
    }
    let js = send_from(&ctx.app, None, "GET", "/docs/scalar.js", &[], None).await;
    assert_eq!(js.status, 200);
    assert!(
        js.headers[header::CONTENT_TYPE]
            .to_str()
            .unwrap()
            .starts_with("text/javascript")
    );
    assert!(js.text.contains("createApiReference"));
    let init = send_from(&ctx.app, None, "GET", "/docs/init.js", &[], None).await;
    assert!(init.text.contains("/api/openapi.json"));

    // Desactivable.
    let app = app_with(&ctx, |c| c.enable_docs = false);
    let r = send_from(&app, None, "GET", "/api/openapi.json", &[], None).await;
    assert_eq!(r.status, 404);
    let r = send_from(&app, None, "GET", "/docs/scalar.js", &[], None).await;
    assert!(!r.text.contains("createApiReference"));
}
