//! Tests de integración: login, logout, perfil, cambio de contraseña, registro,
//! invitaciones y limpieza de sesiones. Requieren KIMEKU_TEST_DATABASE_URL.

use std::sync::Arc;

use axum::body::Body;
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

async fn create_user(
    ctx: &TestCtx,
    role: &str,
    email: &str,
    password_hash: Option<String>,
    client_id: Option<&str>,
) -> String {
    sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, password_hash, role, client_id)
         VALUES ($1, 'Persona', $2, $3, $4, $5) RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(email)
    .bind(password_hash)
    .bind(role)
    .bind(client_id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap()
}

fn argon(pw: &str) -> Option<String> {
    Some(kimeku_core::password::hash_password(pw).unwrap())
}

struct Resp {
    status: StatusCode,
    headers: HeaderMap,
    body: Value,
}

async fn send(
    app: &axum::Router,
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
    let resp = app.clone().oneshot(b.body(body).unwrap()).await.unwrap();
    let status = resp.status();
    let headers = resp.headers().clone();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    let body = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    Resp {
        status,
        headers,
        body,
    }
}

/// `kimeku_session=<token>` a partir de Set-Cookie.
fn session_cookie(h: &HeaderMap) -> Option<String> {
    h.get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|c| c.starts_with("kimeku_session=") && !c.starts_with("kimeku_session=;"))
        .map(|c| c.split(';').next().unwrap().to_owned())
        .filter(|c| c.len() > "kimeku_session=".len())
}

async fn login(ctx: &TestCtx, email: &str, password: &str) -> Resp {
    send(
        &ctx.app,
        "POST",
        "/api/auth/login",
        &[],
        Some(json!({ "email": email, "password": password })),
    )
    .await
}

async fn activity_count(ctx: &TestCtx, entity_id: &str, action: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM activity_log WHERE entity_id = $1 AND action = $2")
        .bind(entity_id)
        .bind(action)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
}

fn with_open_signup(ctx: &TestCtx) -> axum::Router {
    let mut cfg = (*ctx.state.config).clone();
    cfg.open_signup = true;
    let state = AppState {
        config: Arc::new(cfg),
        ..ctx.state.clone()
    };
    kimeku_server::app(state)
}

// ───────────────────────── Login ─────────────────────────

#[tokio::test]
async fn login_sets_secure_cookie_and_me_works() {
    let ctx = ctx!();
    let email = unique_email("login");
    let id = create_user(&ctx, "EDITOR", &email, argon(PW), None).await;

    // El email no distingue mayúsculas.
    let r = login(&ctx, &email.to_uppercase(), PW).await;
    assert_eq!(r.status, 200, "{}", r.body);
    assert_eq!(r.body["id"], id.as_str());
    assert_eq!(r.body["role"], "EDITOR");
    assert_eq!(r.body["authMethod"], "session");
    let csrf = r.body["csrfToken"].as_str().unwrap().to_owned();
    assert!(csrf.len() >= 32);
    let raw_cookie = r
        .headers
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_owned())
        .find(|c| c.starts_with("kimeku_session="))
        .unwrap();
    assert!(raw_cookie.contains("HttpOnly"), "{raw_cookie}");
    assert!(raw_cookie.contains("SameSite=Lax"), "{raw_cookie}");
    assert!(raw_cookie.contains("Path=/"), "{raw_cookie}");
    // Ningún secreto en la respuesta.
    assert!(!r.body.to_string().contains("argon2"));
    let cookie = session_cookie(&r.headers).unwrap();

    let me = send(
        &ctx.app,
        "GET",
        "/api/auth/me",
        &[("cookie", &cookie)],
        None,
    )
    .await;
    assert_eq!(me.status, 200, "{}", me.body);
    assert_eq!(me.body["email"], email.as_str());
    assert_eq!(me.body["csrfToken"], csrf.as_str());
    assert_eq!(me.body["areas"], json!([]));

    assert_eq!(activity_count(&ctx, &id, "login").await, 1);
    let last: Option<bool> =
        sqlx::query_scalar("SELECT last_login_at IS NOT NULL FROM users WHERE id = $1")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(last, Some(true));
}

#[tokio::test]
async fn me_includes_areas_and_client() {
    let ctx = ctx!();
    let client = ctx.client("ACME").await;
    let u = ctx.user("CLIENT", Some(&client)).await;
    let r = ctx.request("GET", "/api/auth/me", Some(&u), None).await;
    assert_eq!(r.0, 200, "{}", r.1);
    assert_eq!(r.1["role"], "CLIENT");
    assert_eq!(r.1["clientId"], client.as_str());

    let e = ctx.user("EDITOR", None).await;
    let area: String =
        sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Ventas') RETURNING id")
            .bind(&ctx.org_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&area)
        .bind(&e.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let r = ctx.request("GET", "/api/auth/me", Some(&e), None).await;
    assert_eq!(r.1["areas"], json!([{ "id": area, "name": "Ventas" }]));
}

#[tokio::test]
async fn me_requires_authentication() {
    let ctx = ctx!();
    let (s, _) = ctx.request("GET", "/api/auth/me", None, None).await;
    assert_eq!(s, 401);
    let r = send(
        &ctx.app,
        "GET",
        "/api/auth/me",
        &[("cookie", "kimeku_session=token-inventado")],
        None,
    )
    .await;
    assert_eq!(r.status, 401);
    let r = send(
        &ctx.app,
        "GET",
        "/api/auth/me",
        &[("x-api-key", "kmk_00000000_abcd")],
        None,
    )
    .await;
    assert_eq!(r.status, 401);
}

#[tokio::test]
async fn login_rejects_bad_credentials_and_blocked_accounts() {
    let ctx = ctx!();
    let ok = unique_email("ok");
    create_user(&ctx, "VIEWER", &ok, argon(PW), None).await;
    assert_eq!(login(&ctx, &ok, "otra-clave-incorrecta").await.status, 401);
    assert_eq!(login(&ctx, &unique_email("nadie"), PW).await.status, 401);

    let disabled = unique_email("off");
    let id = create_user(&ctx, "VIEWER", &disabled, argon(PW), None).await;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(&id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let r = login(&ctx, &disabled, PW).await;
    assert_eq!(r.status, 401);
    assert!(session_cookie(&r.headers).is_none());

    let service = unique_email("svc");
    let id = create_user(&ctx, "EDITOR", &service, argon(PW), None).await;
    sqlx::query("UPDATE users SET is_service = true WHERE id = $1")
        .bind(&id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(login(&ctx, &service, PW).await.status, 401);

    let oauth_only = unique_email("oauth");
    create_user(&ctx, "VIEWER", &oauth_only, None, None).await;
    assert_eq!(login(&ctx, &oauth_only, PW).await.status, 401);

    // Entradas absurdas: 400 sin calcular hashes.
    let long = "x".repeat(10_000);
    assert_eq!(login(&ctx, &ok, &long).await.status, 400);
    assert_eq!(login(&ctx, "", PW).await.status, 400);
    // JSON mal formado / sin Content-Type JSON (protege contra CSRF de formularios).
    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/login",
        &[("content-type", "text/plain")],
        None,
    )
    .await;
    assert!(r.status.is_client_error());
}

#[tokio::test]
async fn legacy_bcrypt_password_is_rehashed() {
    let ctx = ctx!();
    let email = unique_email("v0");
    let hash = bcrypt::hash(PW, 4).unwrap();
    let id = create_user(&ctx, "EDITOR", &email, Some(hash), None).await;
    let r = login(&ctx, &email, PW).await;
    assert_eq!(r.status, 200, "{}", r.body);
    let stored: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
        .bind(&id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert!(stored.starts_with("$argon2id$"), "{stored}");
    // Sigue funcionando con el hash nuevo.
    assert_eq!(login(&ctx, &email, PW).await.status, 200);
    assert_eq!(login(&ctx, &email, "incorrecta-123456").await.status, 401);
}

#[tokio::test]
async fn login_is_rate_limited() {
    let ctx = ctx!();
    let email = unique_email("brute");
    create_user(&ctx, "VIEWER", &email, argon(PW), None).await;
    for _ in 0..5 {
        assert_eq!(login(&ctx, &email, "mala-clave-000").await.status, 401);
    }
    // Bloqueado incluso con la contraseña correcta.
    let r = login(&ctx, &email, PW).await;
    assert_eq!(r.status, 429, "{}", r.body);
    let retry: u64 = r.headers[header::RETRY_AFTER]
        .to_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!((1..=30).contains(&retry));
    // Otro email no se ve afectado.
    let other = unique_email("libre");
    create_user(&ctx, "VIEWER", &other, argon(PW), None).await;
    assert_eq!(login(&ctx, &other, PW).await.status, 200);
}

// ───────────────────────── Logout ─────────────────────────

#[tokio::test]
async fn logout_revokes_session_and_requires_csrf() {
    let ctx = ctx!();
    let u = ctx.user("VIEWER", None).await;
    // Sin CSRF: 403 y la sesión sigue viva.
    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/logout",
        &[("cookie", &u.cookie)],
        None,
    )
    .await;
    assert_eq!(r.status, 403);
    // Código propio, distinto de una falta de permisos (`forbidden`).
    assert_eq!(r.body["error"]["code"], "csrf_invalid", "{}", r.body);
    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/logout",
        &[("cookie", &u.cookie), ("x-csrf-token", "otro-token")],
        None,
    )
    .await;
    assert_eq!(r.status, 403);
    assert_eq!(r.body["error"]["code"], "csrf_invalid", "{}", r.body);
    assert_eq!(
        ctx.request("GET", "/api/auth/me", Some(&u), None).await.0,
        200
    );

    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/logout",
        &[("cookie", &u.cookie), ("x-csrf-token", &u.csrf)],
        None,
    )
    .await;
    assert_eq!(r.status, 204);
    let removal = r.headers[header::SET_COOKIE].to_str().unwrap();
    assert!(
        removal.starts_with("kimeku_session=;") || removal.contains("Max-Age=0"),
        "{removal}"
    );
    assert_eq!(
        ctx.request("GET", "/api/auth/me", Some(&u), None).await.0,
        401
    );
    assert_eq!(activity_count(&ctx, &u.id, "logout").await, 1);

    // Anónimo: 204 igualmente (solo borra la cookie).
    let (s, _) = ctx.request("POST", "/api/auth/logout", None, None).await;
    assert_eq!(s, 204);
}

// ───────────────────────── Cambio de contraseña ─────────────────────────

#[tokio::test]
async fn change_password_flow() {
    let ctx = ctx!();
    let email = unique_email("pwd");
    let id = create_user(&ctx, "VIEWER", &email, argon(PW), None).await;
    let a = login(&ctx, &email, PW).await;
    let b = login(&ctx, &email, PW).await;
    let cookie_a = session_cookie(&a.headers).unwrap();
    let csrf_a = a.body["csrfToken"].as_str().unwrap().to_owned();
    let cookie_b = session_cookie(&b.headers).unwrap();
    let new_pw = "otra-clave-mas-segura-456";
    let hdrs = [
        ("cookie", cookie_a.as_str()),
        ("x-csrf-token", csrf_a.as_str()),
    ];

    // CSRF obligatorio
    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/password",
        &[("cookie", &cookie_a)],
        Some(json!({ "currentPassword": PW, "newPassword": new_pw })),
    )
    .await;
    assert_eq!(r.status, 403);
    assert_eq!(r.body["error"]["code"], "csrf_invalid");
    // Contraseña actual incorrecta
    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/password",
        &hdrs,
        Some(json!({ "currentPassword": "no-es-esta-1234", "newPassword": new_pw })),
    )
    .await;
    assert_eq!(r.status, 400);
    // Demasiado corta
    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/password",
        &hdrs,
        Some(json!({ "currentPassword": PW, "newPassword": "corta" })),
    )
    .await;
    assert_eq!(r.status, 400);
    // Igual a la actual
    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/password",
        &hdrs,
        Some(json!({ "currentPassword": PW, "newPassword": PW })),
    )
    .await;
    assert_eq!(r.status, 400);

    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/password",
        &hdrs,
        Some(json!({ "currentPassword": PW, "newPassword": new_pw })),
    )
    .await;
    assert_eq!(r.status, 204, "{}", r.body);
    // La sesión actual sigue; la otra se cerró.
    let me_a = send(
        &ctx.app,
        "GET",
        "/api/auth/me",
        &[("cookie", &cookie_a)],
        None,
    )
    .await;
    assert_eq!(me_a.status, 200);
    let me_b = send(
        &ctx.app,
        "GET",
        "/api/auth/me",
        &[("cookie", &cookie_b)],
        None,
    )
    .await;
    assert_eq!(me_b.status, 401);
    assert_eq!(login(&ctx, &email, PW).await.status, 401);
    assert_eq!(login(&ctx, &email, new_pw).await.status, 200);
    assert_eq!(activity_count(&ctx, &id, "password_changed").await, 1);

    // Anónimo
    let (s, _) = ctx
        .request(
            "POST",
            "/api/auth/password",
            None,
            Some(json!({ "currentPassword": PW, "newPassword": new_pw })),
        )
        .await;
    assert_eq!(s, 401);
}

#[tokio::test]
async fn change_password_rejected_with_api_key() {
    let ctx = ctx!();
    let u = ctx.user("ADMIN", None).await;
    let (s, v) = ctx
        .request(
            "POST",
            "/api/api-keys",
            Some(&u),
            Some(json!({ "name": "todo", "scopes": ["admin"] })),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let key = v["key"].as_str().unwrap();
    let r = send(
        &ctx.app,
        "POST",
        "/api/auth/password",
        &[("x-api-key", key)],
        Some(
            json!({ "currentPassword": "clave-de-prueba-123", "newPassword": "nueva-clave-12345" }),
        ),
    )
    .await;
    assert_eq!(r.status, 403);
    let me = send(&ctx.app, "GET", "/api/auth/me", &[("x-api-key", key)], None).await;
    assert_eq!(me.status, 200);
    assert_eq!(me.body["authMethod"], "api_key");
    assert_eq!(me.body["csrfToken"], Value::Null);
    assert_eq!(me.body["scopes"], json!(["admin"]));
}

#[tokio::test]
async fn disabled_user_session_stops_working() {
    let ctx = ctx!();
    let u = ctx.user("EDITOR", None).await;
    assert_eq!(
        ctx.request("GET", "/api/auth/me", Some(&u), None).await.0,
        200
    );
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(&u.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(
        ctx.request("GET", "/api/auth/me", Some(&u), None).await.0,
        401
    );
}

// ───────────────────────── Registro ─────────────────────────

#[tokio::test]
async fn register_disabled_by_default() {
    let ctx = ctx!();
    let (s, _) = ctx
        .request(
            "POST",
            "/api/auth/register",
            None,
            Some(json!({ "name": "Ana", "email": unique_email("reg"), "password": PW })),
        )
        .await;
    assert_eq!(s, 403);
}

#[tokio::test]
async fn open_signup_creates_viewer_never_admin() {
    let ctx = ctx!();
    let app = with_open_signup(&ctx);
    // No hay usuarios: aun así el primero NO es ADMIN.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    let email = unique_email("reg");
    let r = send(
        &app,
        "POST",
        "/api/auth/register",
        &[],
        Some(json!({ "name": "Ana", "email": email, "password": PW })),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["role"], "VIEWER");
    let id = r.body["id"].as_str().unwrap().to_owned();
    let cookie = session_cookie(&r.headers).unwrap();
    let me = send(&app, "GET", "/api/auth/me", &[("cookie", &cookie)], None).await;
    assert_eq!(me.status, 200);
    assert_eq!(activity_count(&ctx, &id, "created").await, 1);
    // Campos no esperados (p. ej. role) se ignoran: sigue siendo VIEWER.
    let r = send(
        &app,
        "POST",
        "/api/auth/register",
        &[],
        Some(
            json!({ "name": "Eva", "email": unique_email("reg"), "password": PW, "role": "ADMIN" }),
        ),
    )
    .await;
    assert_eq!(r.status, 201);
    assert_eq!(r.body["role"], "VIEWER");

    // Duplicado (sin distinguir mayúsculas)
    let r = send(
        &app,
        "POST",
        "/api/auth/register",
        &[],
        Some(json!({ "name": "Ana", "email": email.to_uppercase(), "password": PW })),
    )
    .await;
    assert_eq!(r.status, 409);
    // Validaciones
    for body in [
        json!({ "name": "Ana", "email": "no-es-email", "password": PW }),
        json!({ "name": "", "email": unique_email("x"), "password": PW }),
        json!({ "name": "Ana", "email": unique_email("x"), "password": "corta" }),
    ] {
        let r = send(&app, "POST", "/api/auth/register", &[], Some(body)).await;
        assert_eq!(r.status, 400, "{}", r.body);
    }
}

// ───────────────────────── Invitaciones ─────────────────────────

async fn invite(ctx: &TestCtx, admin: &test_support::TestUser, body: Value) -> (String, Value) {
    let (s, v) = ctx
        .request("POST", "/api/users/invitations", Some(admin), Some(body))
        .await;
    assert_eq!(s, 201, "{v}");
    let url = v["url"].as_str().unwrap();
    assert!(url.starts_with("http://localhost:3000/invite/"), "{url}");
    let token = url.rsplit('/').next().unwrap().to_owned();
    assert_eq!(token, v["token"].as_str().unwrap());
    (token, v)
}

#[tokio::test]
async fn invitation_accept_flow_single_use() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let email = unique_email("inv");
    let (token, v) = invite(&ctx, &admin, json!({ "email": email, "role": "EDITOR" })).await;
    // En la BD solo el hash
    let stored: Vec<u8> = sqlx::query_scalar("SELECT token_hash FROM invitations WHERE id = $1")
        .bind(v["invitation"]["id"].as_str().unwrap())
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(
        stored,
        kimeku_core::crypto::sha256(token.as_bytes()).to_vec()
    );

    let (s, info) = ctx
        .request("GET", &format!("/api/auth/invitations/{token}"), None, None)
        .await;
    assert_eq!(s, 200, "{info}");
    assert_eq!(info["email"], email.as_str());
    assert_eq!(info["role"], "EDITOR");
    assert_eq!(info["organizationName"], "Test");

    // Contraseña corta: 400 y la invitación sigue disponible
    let r = send(
        &ctx.app,
        "POST",
        &format!("/api/auth/invitations/{token}/accept"),
        &[],
        Some(json!({ "name": "Nuevo", "password": "corta" })),
    )
    .await;
    assert_eq!(r.status, 400);

    let r = send(
        &ctx.app,
        "POST",
        &format!("/api/auth/invitations/{token}/accept"),
        &[],
        Some(json!({ "name": "Nuevo", "password": PW })),
    )
    .await;
    assert_eq!(r.status, 201, "{}", r.body);
    assert_eq!(r.body["role"], "EDITOR");
    assert_eq!(r.body["email"], email.as_str());
    let new_id = r.body["id"].as_str().unwrap().to_owned();
    assert!(session_cookie(&r.headers).is_some());
    assert_eq!(activity_count(&ctx, &new_id, "created").await, 1);
    assert_eq!(
        activity_count(&ctx, v["invitation"]["id"].as_str().unwrap(), "accepted").await,
        1
    );
    assert_eq!(login(&ctx, &email, PW).await.status, 200);

    // Un solo uso
    let r = send(
        &ctx.app,
        "POST",
        &format!("/api/auth/invitations/{token}/accept"),
        &[],
        Some(json!({ "name": "Otro", "password": PW })),
    )
    .await;
    assert_eq!(r.status, 404);
    let (s, _) = ctx
        .request("GET", &format!("/api/auth/invitations/{token}"), None, None)
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn invitation_expired_malformed_and_client() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let (token, v) = invite(
        &ctx,
        &admin,
        json!({ "email": unique_email("exp"), "role": "VIEWER" }),
    )
    .await;
    sqlx::query("UPDATE invitations SET expires_at = now() - interval '1 minute' WHERE id = $1")
        .bind(v["invitation"]["id"].as_str().unwrap())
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
            Some(json!({ "name": "X", "password": PW })),
        )
        .await;
    assert_eq!(s, 404);

    for bad in ["corto", &"a".repeat(43), &"%".repeat(43)] {
        let (s, _) = ctx
            .request("GET", &format!("/api/auth/invitations/{bad}"), None, None)
            .await;
        assert_eq!(s, 404, "{bad}");
    }

    // Invitación de cliente
    let client = ctx.client("ACME").await;
    let email = unique_email("cli");
    let (token, _) = invite(
        &ctx,
        &admin,
        json!({ "email": email, "role": "CLIENT", "clientId": client }),
    )
    .await;
    let (s, info) = ctx
        .request("GET", &format!("/api/auth/invitations/{token}"), None, None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(info["clientName"], "ACME");
    let (s, me) = ctx
        .request(
            "POST",
            &format!("/api/auth/invitations/{token}/accept"),
            None,
            Some(json!({ "name": "Cliente", "password": PW })),
        )
        .await;
    assert_eq!(s, 201, "{me}");
    assert_eq!(me["role"], "CLIENT");
    assert_eq!(me["clientId"], client.as_str());
}

#[tokio::test]
async fn invitation_for_existing_email_conflicts_and_stays_usable() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let email = unique_email("dup");
    let (token, _) = invite(&ctx, &admin, json!({ "email": email, "role": "VIEWER" })).await;
    // Alguien crea la cuenta por otra vía entretanto.
    create_user(&ctx, "VIEWER", &email, argon(PW), None).await;
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/auth/invitations/{token}/accept"),
            None,
            Some(json!({ "name": "X", "password": PW })),
        )
        .await;
    assert_eq!(s, 409);
    let accepted: bool = sqlx::query_scalar(
        "SELECT accepted_at IS NOT NULL FROM invitations WHERE email = $1::citext",
    )
    .bind(&email)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert!(!accepted, "la transacción debe deshacerse");
}

// ───────────────────────── Limpieza ─────────────────────────

#[tokio::test]
async fn sessions_gc_removes_stale_credentials() {
    let ctx = ctx!();
    let u = ctx.user("VIEWER", None).await;
    let pool = &ctx.state.pool;
    // Sesión revocada hace 8 días y otra expirada hace 8 días.
    for (i, sql) in [
        "INSERT INTO sessions (user_id, token_hash, csrf_token, expires_at, revoked_at)
         VALUES ($1, $2, 'x', now() + interval '1 day', now() - interval '8 days')",
        "INSERT INTO sessions (user_id, token_hash, csrf_token, expires_at)
         VALUES ($1, $2, 'x', now() - interval '8 days')",
        // Revocada ayer: se conserva todavía.
        "INSERT INTO sessions (user_id, token_hash, csrf_token, expires_at, revoked_at)
         VALUES ($1, $2, 'x', now() + interval '1 day', now() - interval '1 day')",
    ]
    .iter()
    .enumerate()
    {
        sqlx::query(sqlx::AssertSqlSafe(sql.to_string()))
            .bind(&u.id)
            .bind(vec![i as u8; 32])
            .execute(pool)
            .await
            .unwrap();
    }
    sqlx::query(
        "INSERT INTO invitations (org_id, email, role, token_hash, expires_at)
         VALUES ($1, 'a@x.io', 'VIEWER', $2, now() - interval '1 hour'),
                ($1, 'b@x.io', 'VIEWER', $3, now() + interval '1 day')",
    )
    .bind(&ctx.org_id)
    .bind(vec![7u8; 32])
    .bind(vec![8u8; 32])
    .execute(pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO one_time_tokens (user_id, purpose, token_hash, expires_at, used_at)
         VALUES ($1, 'password_reset', $2, now() + interval '1 hour', now()),
                ($1, 'password_reset', $3, now() - interval '1 hour', NULL),
                ($1, 'email_verify', $4, now() + interval '1 hour', NULL)",
    )
    .bind(&u.id)
    .bind(vec![1u8; 32])
    .bind(vec![2u8; 32])
    .bind(vec![3u8; 32])
    .execute(pool)
    .await
    .unwrap();

    let stats = kimeku_server::jobs::sessions_gc::run_once(pool)
        .await
        .unwrap()
        .expect("lock libre");
    assert_eq!(stats.sessions, 2);
    assert_eq!(stats.invitations, 1);
    assert_eq!(stats.one_time_tokens, 2);
    // La sesión vigente sigue funcionando.
    assert_eq!(
        ctx.request("GET", "/api/auth/me", Some(&u), None).await.0,
        200
    );
    let status: String =
        sqlx::query_scalar("SELECT last_status FROM scheduler_runs WHERE job_name = 'sessions_gc'")
            .fetch_one(pool)
            .await
            .unwrap();
    assert_eq!(status, "ok");

    // Con el lock tomado por otra "instancia", no hace nada.
    let mut other = pool.acquire().await.unwrap();
    sqlx::query("SELECT pg_advisory_lock($1)")
        .bind(kimeku_server::jobs::sessions_gc::LOCK_KEY)
        .execute(&mut *other)
        .await
        .unwrap();
    assert!(
        kimeku_server::jobs::sessions_gc::run_once(pool)
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn openapi_documents_identity_endpoints() {
    let ctx = ctx!();
    let (s, v) = ctx.request("GET", "/api/openapi.json", None, None).await;
    assert_eq!(s, 200);
    for (path, method, tag) in [
        ("/api/auth/login", "post", "auth"),
        ("/api/auth/logout", "post", "auth"),
        ("/api/auth/me", "get", "auth"),
        ("/api/auth/password", "post", "auth"),
        ("/api/auth/register", "post", "auth"),
        ("/api/auth/invitations/{token}", "get", "auth"),
        ("/api/auth/invitations/{token}/accept", "post", "auth"),
        ("/api/users", "get", "usuarios"),
        ("/api/users/{id}", "get", "usuarios"),
        ("/api/users/{id}", "patch", "usuarios"),
        ("/api/users/{id}", "delete", "usuarios"),
        ("/api/users/invitations", "get", "usuarios"),
        ("/api/users/invitations", "post", "usuarios"),
        ("/api/users/invitations/{id}", "delete", "usuarios"),
        ("/api/api-keys", "get", "api-keys"),
        ("/api/api-keys", "post", "api-keys"),
        ("/api/api-keys/{id}", "delete", "api-keys"),
    ] {
        let op = &v["paths"][path][method];
        assert!(op.is_object(), "{method} {path} no documentado");
        assert_eq!(op["tags"][0], tag, "{method} {path}");
    }
    for schema in [
        "MeResponse",
        "UserView",
        "ApiKeyView",
        "CreatedKey",
        "CreatedInvitation",
    ] {
        assert!(v["components"]["schemas"][schema].is_object(), "{schema}");
    }
}
