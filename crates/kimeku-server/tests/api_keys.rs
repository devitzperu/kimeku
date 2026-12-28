//! Tests de integración: API keys (creación, listado, revocación, verificación y
//! compatibilidad con las claves bcrypt de la v0). Requieren KIMEKU_TEST_DATABASE_URL.

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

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

async fn create_key(ctx: &TestCtx, u: &TestUser, scopes: &[&str]) -> (StatusCode, Value) {
    ctx.request(
        "POST",
        "/api/api-keys",
        Some(u),
        Some(json!({ "name": "integración", "scopes": scopes })),
    )
    .await
}

/// Petición autenticada solo con API key (sin cookie ni CSRF).
async fn with_key(
    ctx: &TestCtx,
    method: &str,
    uri: &str,
    key: &str,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("x-api-key", key);
    let body = match body {
        Some(v) => {
            b = b.header(header::CONTENT_TYPE, "application/json");
            Body::from(v.to_string())
        }
        None => Body::empty(),
    };
    let resp = ctx.raw(b.body(body).unwrap()).await;
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn me_status(ctx: &TestCtx, key: &str) -> StatusCode {
    with_key(ctx, "GET", "/api/auth/me", key, None).await.0
}

#[tokio::test]
async fn create_and_use_key() {
    let ctx = ctx!();
    let viewer = ctx.user("VIEWER", None).await;
    let (s, v) = create_key(
        &ctx,
        &viewer,
        &["read:processes", "read:bitacora", "read:processes"],
    )
    .await;
    assert_eq!(s, 201, "{v}");
    let key = v["key"].as_str().unwrap().to_owned();
    let id = v["id"].as_str().unwrap().to_owned();
    assert!(key.starts_with("kmk_") && key.len() == 141, "{key}");
    assert_eq!(v["prefix"], &key[..12]);
    assert_eq!(v["scopes"], json!(["read:processes", "read:bitacora"]));
    assert_eq!(v["userId"], viewer.id.as_str());
    assert_eq!(v["legacy"], false);

    // En la BD solo el SHA-256
    let (stored, algo): (String, String) =
        sqlx::query_as("SELECT key_hash, hash_algo FROM api_keys WHERE id = $1")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(algo, "sha256");
    assert_eq!(stored, kimeku_core::crypto::sha256_hex(key.as_bytes()));
    assert!(!stored.contains(&key[13..]));

    let (s, me) = with_key(&ctx, "GET", "/api/auth/me", &key, None).await;
    assert_eq!(s, 200, "{me}");
    assert_eq!(me["id"], viewer.id.as_str());
    assert_eq!(me["authMethod"], "api_key");
    // También con Authorization: Bearer
    let req = Request::builder()
        .uri("/api/auth/me")
        .header(header::AUTHORIZATION, format!("Bearer {key}"))
        .body(Body::empty())
        .unwrap();
    assert_eq!(ctx.raw(req).await.status(), 200);
    let used: bool =
        sqlx::query_scalar("SELECT last_used_at IS NOT NULL FROM api_keys WHERE id = $1")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert!(used);

    // Activity sin la clave en texto
    let after: Value = sqlx::query_scalar(
        "SELECT after FROM activity_log WHERE entity_type = 'api_key' AND entity_id = $1 AND action = 'created'",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert!(!after.to_string().contains(&key));

    // Clave manipulada
    let mut bad = key.clone();
    bad.pop();
    bad.push(if key.ends_with('0') { '1' } else { '0' });
    assert_eq!(me_status(&ctx, &bad).await, 401);
    assert_eq!(me_status(&ctx, &format!("{}_x", &key[..12])).await, 401);
    assert_eq!(me_status(&ctx, "kmk_zzzzzzzz_abc").await, 401);
    assert_eq!(me_status(&ctx, &"k".repeat(1000)).await, 401);
}

#[tokio::test]
async fn scopes_are_limited_by_role() {
    let ctx = ctx!();
    let viewer = ctx.user("VIEWER", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let client = ctx.client("ACME").await;
    let cli = ctx.user("CLIENT", Some(&client)).await;

    assert_eq!(create_key(&ctx, &viewer, &["write:processes"]).await.0, 400);
    assert_eq!(create_key(&ctx, &viewer, &["execute:flows"]).await.0, 400);
    assert_eq!(create_key(&ctx, &viewer, &["admin"]).await.0, 400);
    assert_eq!(create_key(&ctx, &editor, &["admin"]).await.0, 400);
    assert_eq!(
        create_key(
            &ctx,
            &editor,
            &["write:processes", "execute:flows", "read:todos"]
        )
        .await
        .0,
        201
    );
    assert_eq!(create_key(&ctx, &admin, &["admin"]).await.0, 201);
    assert_eq!(create_key(&ctx, &cli, &["read:processes"]).await.0, 403);
    assert_eq!(create_key(&ctx, &viewer, &[]).await.0, 400);
    assert_eq!(create_key(&ctx, &viewer, &["read:todo"]).await.0, 400);
    assert_eq!(
        ctx.request(
            "POST",
            "/api/api-keys",
            None,
            Some(json!({"name":"x","scopes":["read:processes"]}))
        )
        .await
        .0,
        401
    );

    // Nombre y caducidad
    for body in [
        json!({ "name": "", "scopes": ["read:processes"] }),
        json!({ "name": "x".repeat(101), "scopes": ["read:processes"] }),
        json!({ "name": "x", "scopes": ["read:processes"], "expiresAt": "2001-01-01T00:00:00Z" }),
        json!({ "name": "x", "scopes": ["read:processes"], "expiresAt": "2999-01-01T00:00:00Z" }),
        json!({ "name": "x", "scopes": ["read:processes"], "expiresAt": "mañana" }),
    ] {
        let (s, _) = ctx
            .request("POST", "/api/api-keys", Some(&viewer), Some(body.clone()))
            .await;
        assert!(s.is_client_error() && s != 401 && s != 403, "{body} → {s}");
    }
    let exp = (jiff::Timestamp::now() + jiff::SignedDuration::from_hours(48)).to_string();
    let (s, v) = ctx
        .request(
            "POST",
            "/api/api-keys",
            Some(&viewer),
            Some(json!({ "name": "temporal", "scopes": ["read:processes"], "expiresAt": exp })),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    assert!(v["expiresAt"].as_str().unwrap().ends_with('Z'));
}

#[tokio::test]
async fn key_without_admin_scope_cannot_manage_keys() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let (_, v) = create_key(&ctx, &admin, &["read:processes", "write:processes"]).await;
    let key = v["key"].as_str().unwrap().to_owned();
    // Crear otra clave requiere scope admin
    let (s, _) = with_key(
        &ctx,
        "POST",
        "/api/api-keys",
        &key,
        Some(json!({ "name": "x", "scopes": ["read:processes"] })),
    )
    .await;
    assert_eq!(s, 403);
    assert_eq!(
        with_key(&ctx, "GET", "/api/api-keys", &key, None).await.0,
        403
    );

    // Ni siquiera con scope admin: una API key nunca crea API keys (la nueva sobreviviría
    // a la revocación de la original).
    let (_, v) = create_key(&ctx, &admin, &["admin"]).await;
    let admin_key = v["key"].as_str().unwrap().to_owned();
    let (s, v) = with_key(
        &ctx,
        "POST",
        "/api/api-keys",
        &admin_key,
        Some(json!({ "name": "hija", "scopes": ["read:processes"] })),
    )
    .await;
    assert_eq!(s, 403, "{v}");
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM api_keys WHERE name = 'hija'")
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // Con scope admin sí puede listar todas.
    assert_eq!(
        with_key(&ctx, "GET", "/api/api-keys?all=true", &admin_key, None)
            .await
            .0,
        200
    );
}

#[tokio::test]
async fn list_own_and_all() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    create_key(&ctx, &admin, &["admin"]).await;
    create_key(&ctx, &editor, &["read:processes"]).await;
    create_key(&ctx, &editor, &["read:bitacora"]).await;

    let (s, v) = ctx
        .request("GET", "/api/api-keys", Some(&editor), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v.as_array().unwrap().len(), 2);
    assert!(
        v.as_array()
            .unwrap()
            .iter()
            .all(|k| k["userId"] == editor.id.as_str())
    );
    assert!(!v.to_string().contains("keyHash") && v[0].get("key").is_none());
    let (s, _) = ctx
        .request("GET", "/api/api-keys?all=true", Some(&editor), None)
        .await;
    assert_eq!(s, 403);

    let (s, v) = ctx
        .request("GET", "/api/api-keys", Some(&admin), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v.as_array().unwrap().len(), 1);
    let (s, v) = ctx
        .request("GET", "/api/api-keys?all=true", Some(&admin), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v.as_array().unwrap().len(), 3);

    // Otra organización no aparece
    let org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', 'otra') RETURNING id",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let foreign: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, role) VALUES ($1, 'X', 'x@otra.local', 'ADMIN') RETURNING id",
    )
    .bind(&org)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO api_keys (org_id, user_id, name, prefix, key_hash, scopes)
         VALUES ($1, $2, 'ajena', 'kmk_ffffffff', 'x', '{admin}')",
    )
    .bind(&org)
    .bind(&foreign)
    .execute(&ctx.state.pool)
    .await
    .unwrap();
    let (_, v) = ctx
        .request("GET", "/api/api-keys?all=true", Some(&admin), None)
        .await;
    assert_eq!(v.as_array().unwrap().len(), 3);

    let client = ctx.client("ACME").await;
    let cli = ctx.user("CLIENT", Some(&client)).await;
    assert_eq!(
        ctx.request("GET", "/api/api-keys", Some(&cli), None)
            .await
            .0,
        403
    );
    assert_eq!(ctx.request("GET", "/api/api-keys", None, None).await.0, 401);
}

#[tokio::test]
async fn revoke_keys() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;
    let (_, v) = create_key(&ctx, &editor, &["read:processes"]).await;
    let (id, key) = (
        v["id"].as_str().unwrap().to_owned(),
        v["key"].as_str().unwrap().to_owned(),
    );
    let uri = format!("/api/api-keys/{id}");

    // Otro usuario no ADMIN: 404 (no la ve)
    assert_eq!(ctx.request("DELETE", &uri, Some(&other), None).await.0, 404);
    assert_eq!(ctx.request("DELETE", &uri, None, None).await.0, 401);
    // Sin CSRF
    let req = Request::builder()
        .method("DELETE")
        .uri(&uri)
        .header(header::COOKIE, &editor.cookie)
        .body(Body::empty())
        .unwrap();
    let resp = ctx.raw(req).await;
    assert_eq!(resp.status(), 403);
    let body = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["error"]["code"], "csrf_invalid");
    assert_eq!(me_status(&ctx, &key).await, 200);

    assert_eq!(
        ctx.request("DELETE", &uri, Some(&editor), None).await.0,
        204
    );
    assert_eq!(me_status(&ctx, &key).await, 401);
    // Idempotente
    assert_eq!(
        ctx.request("DELETE", &uri, Some(&editor), None).await.0,
        204
    );
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'api_key' AND entity_id = $1 AND action = 'revoked'",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 1);

    // ADMIN revoca la de otro
    let (_, v) = create_key(&ctx, &other, &["read:processes"]).await;
    let other_key = v["key"].as_str().unwrap().to_owned();
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/api-keys/{}", v["id"].as_str().unwrap()),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 204);
    assert_eq!(me_status(&ctx, &other_key).await, 401);
    assert_eq!(
        ctx.request("DELETE", "/api/api-keys/no-existe", Some(&admin), None)
            .await
            .0,
        404
    );
}

#[tokio::test]
async fn invalid_key_states_are_rejected() {
    let ctx = ctx!();
    let editor = ctx.user("EDITOR", None).await;
    let pool = &ctx.state.pool;

    // Expirada
    let (_, v) = create_key(&ctx, &editor, &["read:processes"]).await;
    sqlx::query("UPDATE api_keys SET expires_at = now() - interval '1 second' WHERE id = $1")
        .bind(v["id"].as_str().unwrap())
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(me_status(&ctx, v["key"].as_str().unwrap()).await, 401);

    // Usuario desactivado
    let (_, v) = create_key(&ctx, &editor, &["read:processes"]).await;
    let key = v["key"].as_str().unwrap().to_owned();
    assert_eq!(me_status(&ctx, &key).await, 200);
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(&editor.id)
        .execute(pool)
        .await
        .unwrap();
    assert_eq!(me_status(&ctx, &key).await, 401);

    // Usuario CLIENT (clave insertada a mano): los clientes no usan la API pública
    let client = ctx.client("ACME").await;
    let cli = ctx.user("CLIENT", Some(&client)).await;
    let k = kimeku_server::auth::api_key::generate();
    sqlx::query(
        "INSERT INTO api_keys (org_id, user_id, name, prefix, key_hash, scopes)
         VALUES ($1, $2, 'cli', $3, $4, '{read:processes}')",
    )
    .bind(&ctx.org_id)
    .bind(&cli.id)
    .bind(&k.prefix)
    .bind(&k.hash)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(me_status(&ctx, &k.plaintext).await, 401);

    // Clave registrada en otra organización que la de su usuario
    let org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', 'otra') RETURNING id",
    )
    .fetch_one(pool)
    .await
    .unwrap();
    let admin = ctx.user("ADMIN", None).await;
    let k = kimeku_server::auth::api_key::generate();
    sqlx::query(
        "INSERT INTO api_keys (org_id, user_id, name, prefix, key_hash, scopes)
         VALUES ($1, $2, 'cruzada', $3, $4, '{admin}')",
    )
    .bind(&org)
    .bind(&admin.id)
    .bind(&k.prefix)
    .bind(&k.hash)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(me_status(&ctx, &k.plaintext).await, 401);

    // Clave de una cuenta de servicio: sí funciona (es su propósito)
    let svc: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, role, is_service) VALUES ($1, 'CI', 'ci@test.local', 'EDITOR', true) RETURNING id",
    )
    .bind(&ctx.org_id)
    .fetch_one(pool)
    .await
    .unwrap();
    let k = kimeku_server::auth::api_key::generate();
    sqlx::query(
        "INSERT INTO api_keys (org_id, user_id, name, prefix, key_hash, scopes)
         VALUES ($1, $2, 'ci', $3, $4, '{read:processes}')",
    )
    .bind(&ctx.org_id)
    .bind(&svc)
    .bind(&k.prefix)
    .bind(&k.hash)
    .execute(pool)
    .await
    .unwrap();
    assert_eq!(me_status(&ctx, &k.plaintext).await, 200);
}

#[tokio::test]
async fn legacy_v0_bcrypt_key_works_and_is_migrated() {
    let ctx = ctx!();
    let editor = ctx.user("EDITOR", None).await;
    // Formato de la v0: dia_<prefijo base64url (puede tener '_')>_<secreto>
    let prefix = "dia_a_B-9x";
    let plaintext = format!("{prefix}_QmFzZTY0dXJsU2VjcmV0VmFsdWVfMTIzNDU2");
    let hash = bcrypt::hash(&plaintext, 4).unwrap();
    let id: String = sqlx::query_scalar(
        "INSERT INTO api_keys (org_id, user_id, name, prefix, hash_algo, key_hash, scopes)
         VALUES ($1, $2, 'v0', $3, 'bcrypt', $4, '{read:processes,write:bitacora}') RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(&editor.id)
    .bind(prefix)
    .bind(&hash)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();

    let (s, v) = with_key(&ctx, "GET", "/api/auth/me", &plaintext, None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["scopes"], json!(["read:processes", "write:bitacora"]));
    let (algo, stored): (String, String) =
        sqlx::query_as("SELECT hash_algo, key_hash FROM api_keys WHERE id = $1")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(algo, "sha256");
    assert_eq!(
        stored,
        kimeku_core::crypto::sha256_hex(plaintext.as_bytes())
    );
    // Sigue funcionando tras la migración; una variante incorrecta no.
    assert_eq!(me_status(&ctx, &plaintext).await, 200);
    assert_eq!(me_status(&ctx, &format!("{plaintext}x")).await, 401);
    assert_eq!(me_status(&ctx, "dia_a_B-9x_otro-secreto").await, 401);
    assert_eq!(me_status(&ctx, "dia_noexiste_abc").await, 401);
}
