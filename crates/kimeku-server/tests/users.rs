//! Tests de integración: usuarios e invitaciones. Requieren KIMEKU_TEST_DATABASE_URL.

use axum::body::Body;
use axum::http::{Request, header};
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

/// Crea otra organización con un usuario ADMIN (sin sesión) y devuelve `(org_id, user_id)`.
async fn other_org_user(ctx: &TestCtx) -> (String, String) {
    let org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', $1) RETURNING id",
    )
    .bind(kimeku_core::ids::new_id())
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let user: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, role) VALUES ($1, 'Ajeno', $2, 'ADMIN') RETURNING id",
    )
    .bind(&org)
    .bind(format!("{}@otra.local", kimeku_core::ids::new_id()))
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    (org, user)
}

async fn activity(
    ctx: &TestCtx,
    entity_id: &str,
    action: &str,
) -> Vec<(Option<String>, Option<Value>, Option<Value>)> {
    sqlx::query_as(
        "SELECT actor_id, before, after FROM activity_log WHERE entity_id = $1 AND action = $2",
    )
    .bind(entity_id)
    .bind(action)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap()
}

async fn without_csrf(ctx: &TestCtx, method: &str, uri: &str, u: &TestUser, body: Value) -> u16 {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::COOKIE, &u.cookie)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    ctx.raw(req).await.status().as_u16()
}

// ───────────────────────── Listar y ver ─────────────────────────

#[tokio::test]
async fn list_users_permissions_and_org_isolation() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let client = ctx.client("ACME").await;
    let cli = ctx.user("CLIENT", Some(&client)).await;
    let (_, foreign) = other_org_user(&ctx).await;

    assert_eq!(ctx.request("GET", "/api/users", None, None).await.0, 401);
    assert_eq!(
        ctx.request("GET", "/api/users", Some(&cli), None).await.0,
        403
    );

    let (s, v) = ctx.request("GET", "/api/users", Some(&viewer), None).await;
    assert_eq!(s, 200, "{v}");
    let ids: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|u| u["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 3);
    assert!(ids.contains(&admin.id.as_str()) && ids.contains(&cli.id.as_str()));
    assert!(!ids.contains(&foreign.as_str()));
    assert!(
        !v.to_string().contains("argon2"),
        "sin hashes en la respuesta"
    );
    assert_eq!(v["nextCursor"], Value::Null);

    // Paginación
    let (s, p1) = ctx
        .request("GET", "/api/users?limit=2", Some(&admin), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(p1["items"].as_array().unwrap().len(), 2);
    let cursor = p1["nextCursor"].as_str().unwrap();
    let (s, p2) = ctx
        .request(
            "GET",
            &format!("/api/users?limit=2&cursor={cursor}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(p2["items"].as_array().unwrap().len(), 1);
    assert_eq!(p2["nextCursor"], Value::Null);
}

#[tokio::test]
async fn get_user_visibility() {
    let ctx = ctx!();
    let viewer = ctx.user("VIEWER", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let client = ctx.client("ACME").await;
    let cli = ctx.user("CLIENT", Some(&client)).await;
    let (_, foreign) = other_org_user(&ctx).await;

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/users/{}", editor.id),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["role"], "EDITOR");
    // Otra organización: 404
    let (s, _) = ctx
        .request("GET", &format!("/api/users/{foreign}"), Some(&viewer), None)
        .await;
    assert_eq!(s, 404);
    // CLIENT: solo a sí mismo
    let (s, v) = ctx
        .request("GET", &format!("/api/users/{}", cli.id), Some(&cli), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["clientId"], client.as_str());
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/users/{}", editor.id),
            Some(&cli),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request("GET", "/api/users/no-existe", Some(&viewer), None)
        .await;
    assert_eq!(s, 404);
    assert_eq!(
        ctx.request("GET", &format!("/api/users/{}", editor.id), None, None)
            .await
            .0,
        401
    );
}

// ───────────────────────── Modificar ─────────────────────────

#[tokio::test]
async fn self_can_rename_but_not_change_role() {
    let ctx = ctx!();
    let viewer = ctx.user("VIEWER", None).await;
    let other = ctx.user("EDITOR", None).await;
    let uri = format!("/api/users/{}", viewer.id);

    let (s, v) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&viewer),
            Some(json!({ "name": "  Nuevo Nombre " })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["name"], "Nuevo Nombre");
    assert_eq!(activity(&ctx, &viewer.id, "updated").await.len(), 1);

    let (s, _) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&viewer),
            Some(json!({ "role": "ADMIN" })),
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&viewer),
            Some(json!({ "disabled": false })),
        )
        .await;
    assert_eq!(s, 403);
    // Nombre de otro: 403 (lo ve, pero no puede editarlo)
    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/users/{}", other.id),
            Some(&viewer),
            Some(json!({ "name": "X" })),
        )
        .await;
    assert_eq!(s, 403);
    // Validación
    let (s, _) = ctx
        .request("PATCH", &uri, Some(&viewer), Some(json!({ "name": "" })))
        .await;
    assert_eq!(s, 400);
    // Campos desconocidos (p. ej. email, passwordHash) se rechazan
    let (s, _) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&viewer),
            Some(json!({ "passwordHash": "x" })),
        )
        .await;
    assert!(s.is_client_error());
    // Sin CSRF
    assert_eq!(
        without_csrf(&ctx, "PATCH", &uri, &viewer, json!({ "name": "Y" })).await,
        403
    );
}

#[tokio::test]
async fn admin_changes_role_client_and_disabled() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let target = ctx.user("VIEWER", None).await;
    let uri = format!("/api/users/{}", target.id);
    let client = ctx.client("ACME").await;
    let (foreign_org, foreign) = other_org_user(&ctx).await;
    let foreign_client: String =
        sqlx::query_scalar("INSERT INTO clients (org_id, name) VALUES ($1, 'X') RETURNING id")
            .bind(&foreign_org)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();

    let (s, v) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "role": "EDITOR" })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["role"], "EDITOR");
    let log = activity(&ctx, &target.id, "role_changed").await;
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].0.as_deref(), Some(admin.id.as_str()));
    assert_eq!(log[0].1.as_ref().unwrap()["role"], "VIEWER");
    assert_eq!(log[0].2.as_ref().unwrap()["role"], "EDITOR");

    // CLIENT exige clientId de la misma organización
    let (s, _) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "role": "CLIENT" })),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "role": "CLIENT", "clientId": foreign_client })),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request("PATCH", &uri, Some(&admin), Some(json!({ "role": "JEFE" })))
        .await;
    assert_eq!(s, 400);
    let (s, v) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "role": "CLIENT", "clientId": client })),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["clientId"], client.as_str());
    // Volver a interno limpia clientId
    let (s, v) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "role": "VIEWER" })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["clientId"], Value::Null);

    // Desactivar: cierra sus sesiones
    assert_eq!(
        ctx.request("GET", "/api/auth/me", Some(&target), None)
            .await
            .0,
        200
    );
    let (s, v) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "disabled": true })),
        )
        .await;
    assert_eq!(s, 200);
    assert!(v["disabledAt"].is_string());
    assert_eq!(activity(&ctx, &target.id, "disabled").await.len(), 1);
    assert_eq!(
        ctx.request("GET", "/api/auth/me", Some(&target), None)
            .await
            .0,
        401
    );
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(&target.id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(open, 0);
    let (s, v) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "disabled": false })),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["disabledAt"], Value::Null);

    // Otra organización: 404
    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/users/{foreign}"),
            Some(&admin),
            Some(json!({ "role": "VIEWER" })),
        )
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn editor_cannot_manage_users() {
    let ctx = ctx!();
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let uri = format!("/api/users/{}", viewer.id);
    for body in [
        json!({ "role": "EDITOR" }),
        json!({ "disabled": true }),
        json!({ "name": "X" }),
    ] {
        let (s, _) = ctx.request("PATCH", &uri, Some(&editor), Some(body)).await;
        assert_eq!(s, 403);
    }
    let (s, _) = ctx.request("DELETE", &uri, Some(&editor), None).await;
    assert_eq!(s, 403);
}

#[tokio::test]
async fn last_active_admin_is_protected() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let uri = format!("/api/users/{}", admin.id);
    let (s, v) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "role": "EDITOR" })),
        )
        .await;
    assert_eq!(s, 409, "{v}");
    let (s, _) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "disabled": true })),
        )
        .await;
    assert_eq!(s, 400, "no puede desactivarse a sí mismo");
    let (s, _) = ctx.request("DELETE", &uri, Some(&admin), None).await;
    assert_eq!(s, 403, "no puede borrarse a sí mismo");

    // Un ADMIN desactivado o de servicio no cuenta como "otro administrador".
    let disabled_admin = ctx.user("ADMIN", None).await;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(&disabled_admin.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let service_admin = ctx.user("ADMIN", None).await;
    sqlx::query("UPDATE users SET is_service = true WHERE id = $1")
        .bind(&service_admin.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, _) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "role": "VIEWER" })),
        )
        .await;
    assert_eq!(s, 409);

    // Con un segundo ADMIN activo, sí puede bajar de rol.
    let second = ctx.user("ADMIN", None).await;
    let (s, _) = ctx
        .request(
            "PATCH",
            &uri,
            Some(&admin),
            Some(json!({ "role": "EDITOR" })),
        )
        .await;
    assert_eq!(s, 200);
    // Y ahora el segundo es el último.
    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/users/{}", second.id),
            Some(&second),
            Some(json!({ "role": "VIEWER" })),
        )
        .await;
    assert_eq!(s, 409);
}

#[tokio::test]
async fn admin_deletes_user() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let target = ctx.user("EDITOR", None).await;
    let (_, foreign) = other_org_user(&ctx).await;
    let uri = format!("/api/users/{}", target.id);
    let (s, _) = ctx.request("DELETE", &uri, None, None).await;
    assert_eq!(s, 401);
    let (s, _) = ctx.request("DELETE", &uri, Some(&admin), None).await;
    assert_eq!(s, 204);
    let (s, _) = ctx.request("GET", &uri, Some(&admin), None).await;
    assert_eq!(s, 404);
    let log = activity(&ctx, &target.id, "deleted").await;
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].1.as_ref().unwrap()["role"], "EDITOR");
    let (s, _) = ctx.request("DELETE", &uri, Some(&admin), None).await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/users/{foreign}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 404);
    // CLIENT
    let client = ctx.client("ACME").await;
    let cli = ctx.user("CLIENT", Some(&client)).await;
    let other = ctx.user("VIEWER", None).await;
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/users/{}", other.id),
            Some(&cli),
            None,
        )
        .await;
    assert_eq!(s, 404);
}

// ───────────────────────── Invitaciones ─────────────────────────

#[tokio::test]
async fn invitations_admin_only() {
    let ctx = ctx!();
    let editor = ctx.user("EDITOR", None).await;
    let client = ctx.client("ACME").await;
    let cli = ctx.user("CLIENT", Some(&client)).await;
    let body = json!({ "email": "nuevo@test.local", "role": "VIEWER" });
    assert_eq!(
        ctx.request("POST", "/api/users/invitations", None, Some(body.clone()))
            .await
            .0,
        401
    );
    for u in [&editor, &cli] {
        let (s, _) = ctx
            .request(
                "POST",
                "/api/users/invitations",
                Some(u),
                Some(body.clone()),
            )
            .await;
        assert_eq!(s, 403);
        let (s, _) = ctx
            .request("GET", "/api/users/invitations", Some(u), None)
            .await;
        assert_eq!(s, 403);
    }
}

#[tokio::test]
async fn invitation_create_list_revoke() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let existing = ctx.user("VIEWER", None).await;
    let existing_email: String = sqlx::query_scalar("SELECT email::text FROM users WHERE id = $1")
        .bind(&existing.id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();

    // Validaciones
    for (body, code) in [
        (
            json!({ "email": existing_email.to_uppercase(), "role": "VIEWER" }),
            409,
        ),
        (json!({ "email": "x@test.local", "role": "SUPER" }), 400),
        (json!({ "email": "no-email", "role": "VIEWER" }), 400),
        (json!({ "email": "c@test.local", "role": "CLIENT" }), 400),
        (
            json!({ "email": "c@test.local", "role": "CLIENT", "clientId": "inventado" }),
            400,
        ),
        (
            json!({ "email": "t@test.local", "role": "VIEWER", "expiresInHours": 0 }),
            400,
        ),
        (
            json!({ "email": "t@test.local", "role": "VIEWER", "expiresInHours": 100000 }),
            400,
        ),
    ] {
        let (s, v) = ctx
            .request(
                "POST",
                "/api/users/invitations",
                Some(&admin),
                Some(body.clone()),
            )
            .await;
        assert_eq!(s, code, "{body} → {v}");
    }

    let (s, v) = ctx
        .request(
            "POST",
            "/api/users/invitations",
            Some(&admin),
            Some(json!({ "email": "Nueva@Test.local", "role": "ADMIN", "expiresInHours": 2 })),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let id = v["invitation"]["id"].as_str().unwrap().to_owned();
    assert_eq!(v["invitation"]["email"], "nueva@test.local");
    assert_eq!(v["invitation"]["status"], "pending");
    let token = v["token"].as_str().unwrap().to_owned();
    assert_eq!(activity(&ctx, &id, "created").await.len(), 1);
    assert!(
        !activity(&ctx, &id, "created").await[0]
            .2
            .as_ref()
            .unwrap()
            .to_string()
            .contains(&token)
    );

    // Reinvitar reemplaza la pendiente
    let (s, v2) = ctx
        .request(
            "POST",
            "/api/users/invitations",
            Some(&admin),
            Some(json!({ "email": "nueva@test.local", "role": "EDITOR" })),
        )
        .await;
    assert_eq!(s, 201);
    let id2 = v2["invitation"]["id"].as_str().unwrap().to_owned();
    let (s, _) = ctx
        .request("GET", &format!("/api/auth/invitations/{token}"), None, None)
        .await;
    assert_eq!(s, 404, "la invitación reemplazada ya no vale");

    let (s, list) = ctx
        .request("GET", "/api/users/invitations", Some(&admin), None)
        .await;
    assert_eq!(s, 200);
    let arr = list.as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["id"], id2.as_str());
    assert!(arr[0].get("token").is_none() && !list.to_string().contains("tokenHash"));

    // Revocar
    let token2 = v2["token"].as_str().unwrap().to_owned();
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/users/invitations/{id2}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 204);
    assert_eq!(activity(&ctx, &id2, "revoked").await.len(), 1);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/auth/invitations/{token2}/accept"),
            None,
            Some(json!({ "name": "X", "password": "una-clave-segura-123" })),
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/users/invitations/{id2}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn invitation_other_org_is_not_found() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let (org, _) = other_org_user(&ctx).await;
    let inv: String = sqlx::query_scalar(
        "INSERT INTO invitations (org_id, email, role, token_hash, expires_at)
         VALUES ($1, 'z@otra.local', 'VIEWER', $2, now() + interval '1 day') RETURNING id",
    )
    .bind(&org)
    .bind(vec![9u8; 32])
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/users/invitations/{inv}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let (s, list) = ctx
        .request("GET", "/api/users/invitations", Some(&admin), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(list, json!([]));
    // Sin CSRF
    assert_eq!(
        without_csrf(
            &ctx,
            "POST",
            "/api/users/invitations",
            &admin,
            json!({ "email": "q@test.local", "role": "VIEWER" })
        )
        .await,
        403
    );
}

#[tokio::test]
async fn users_api_requires_admin_scope_for_api_keys() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let (s, v) = ctx
        .request(
            "POST",
            "/api/api-keys",
            Some(&admin),
            Some(json!({ "name": "lectura", "scopes": ["read:processes"] })),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let key = v["key"].as_str().unwrap();
    let req = |uri: &str| {
        Request::builder()
            .uri(uri)
            .header("x-api-key", key)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(ctx.raw(req("/api/users")).await.status(), 403);
    // Su propio perfil sí.
    assert_eq!(
        ctx.raw(req(&format!("/api/users/{}", admin.id)))
            .await
            .status(),
        200
    );
}
