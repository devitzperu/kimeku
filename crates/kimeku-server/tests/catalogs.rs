//! Tests de integración de catálogos: áreas (+ miembros), clientes, etiquetas y organigrama.
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, cada test se omite).

use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

async fn ctx() -> Option<TestCtx> {
    let c = test_support::setup().await;
    if c.is_none() {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
    }
    c
}

async fn other_org_admin(ctx: &TestCtx) -> TestUser {
    let org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', $1) RETURNING id",
    )
    .bind(format!("otra-{}", kimeku_core::ids::new_id()))
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, role) VALUES ($1, 'Ajeno', $2, 'ADMIN') RETURNING id",
    )
    .bind(&org)
    .bind(format!("{}@otra.local", kimeku_core::ids::new_id()))
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let (token, csrf) = kimeku_server::auth::session::create(&ctx.state, &id, None, None)
        .await
        .unwrap();
    TestUser {
        id,
        cookie: format!("{}={token}", kimeku_server::auth::SESSION_COOKIE),
        csrf,
    }
}

async fn actions(ctx: &TestCtx, entity_type: &str, entity_id: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT action FROM activity_log WHERE entity_type = $1 AND entity_id = $2 ORDER BY id",
    )
    .bind(entity_type)
    .bind(entity_id)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap()
}

fn len(v: &Value) -> usize {
    v["items"].as_array().map(Vec::len).unwrap_or(0)
}

#[tokio::test]
async fn catalogs_require_auth_and_hide_from_clients() {
    let Some(ctx) = ctx().await else { return };
    let c = ctx.client("Cliente").await;
    let client_user = ctx.user("CLIENT", Some(&c)).await;
    for uri in ["/api/areas", "/api/clients", "/api/tags", "/api/org-nodes"] {
        let (s, _) = ctx.request("GET", uri, None, None).await;
        assert_eq!(s, 401, "{uri}");
        let (s, _) = ctx.request("GET", uri, Some(&client_user), None).await;
        assert_eq!(s, 403, "{uri}");
        let (s, _) = ctx
            .request("POST", uri, Some(&client_user), Some(json!({"name": "x"})))
            .await;
        assert_eq!(s, 403, "{uri}");
    }
}

#[tokio::test]
async fn areas_crud_and_members() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let c = ctx.client("Cliente").await;
    let client_user = ctx.user("CLIENT", Some(&c)).await;

    let (s, _) = ctx
        .request(
            "POST",
            "/api/areas",
            Some(&editor),
            Some(json!({"name": "Ventas"})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/areas",
            Some(&admin),
            Some(json!({"name": " "})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, a) = ctx
        .request(
            "POST",
            "/api/areas",
            Some(&admin),
            Some(json!({"name": "Ventas", "description": "Equipo comercial"})),
        )
        .await;
    assert_eq!(s, 201, "{a}");
    let id = a["id"].as_str().unwrap().to_owned();

    let (s, list) = ctx.request("GET", "/api/areas", Some(&viewer), None).await;
    assert_eq!(s, 200);
    assert_eq!(len(&list), 1);
    let (s, _) = ctx
        .request("GET", &format!("/api/areas/{id}"), Some(&viewer), None)
        .await;
    assert_eq!(s, 200);

    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/areas/{id}"),
            Some(&editor),
            Some(json!({"name": "x"})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, a) = ctx
        .request(
            "PUT",
            &format!("/api/areas/{id}"),
            Some(&admin),
            Some(json!({"name": "Ventas y marketing"})),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(a["name"], "Ventas y marketing");
    assert_eq!(a["description"], Value::Null);

    // Miembros (solo ADMIN).
    let members_uri = format!("/api/areas/{id}/members");
    let (s, _) = ctx.request("GET", &members_uri, Some(&viewer), None).await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "POST",
            &members_uri,
            Some(&editor),
            Some(json!({"userId": viewer.id})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "POST",
            &members_uri,
            Some(&admin),
            Some(json!({"userId": viewer.id})),
        )
        .await;
    assert_eq!(s, 204);
    let (s, _) = ctx
        .request(
            "POST",
            &members_uri,
            Some(&admin),
            Some(json!({"userId": viewer.id})),
        )
        .await;
    assert_eq!(s, 409);
    let (s, _) = ctx
        .request(
            "POST",
            &members_uri,
            Some(&admin),
            Some(json!({"userId": client_user.id})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request(
            "POST",
            &members_uri,
            Some(&admin),
            Some(json!({"userId": "nadie"})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, m) = ctx.request("GET", &members_uri, Some(&admin), None).await;
    assert_eq!(s, 200);
    assert_eq!(m["items"][0]["userId"], viewer.id.as_str());
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("{members_uri}/{}", viewer.id),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 204);
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("{members_uri}/{}", viewer.id),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 404);

    // Otra organización → 404.
    let stranger = other_org_admin(&ctx).await;
    let (s, _) = ctx
        .request("GET", &format!("/api/areas/{id}"), Some(&stranger), None)
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/areas/{id}"), Some(&stranger), None)
        .await;
    assert_eq!(s, 404);
    let (_, list) = ctx
        .request("GET", "/api/areas", Some(&stranger), None)
        .await;
    assert_eq!(len(&list), 0);

    let (s, _) = ctx
        .request("DELETE", &format!("/api/areas/{id}"), Some(&editor), None)
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/areas/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, 204);
    assert_eq!(
        actions(&ctx, "area", &id).await,
        vec![
            "created",
            "updated",
            "member_added",
            "member_removed",
            "deleted"
        ]
    );
}

#[tokio::test]
async fn clients_crud_and_users() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let viewer = ctx.user("VIEWER", None).await;

    let (s, _) = ctx
        .request(
            "POST",
            "/api/clients",
            Some(&viewer),
            Some(json!({"name": "ACME"})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, c) = ctx
        .request(
            "POST",
            "/api/clients",
            Some(&admin),
            Some(json!({"name": "ACME"})),
        )
        .await;
    assert_eq!(s, 201, "{c}");
    let id = c["id"].as_str().unwrap().to_owned();
    let cu = ctx.user("CLIENT", Some(&id)).await;

    let (s, list) = ctx
        .request("GET", "/api/clients", Some(&viewer), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(list["items"][0]["userCount"], 1);
    let (s, users) = ctx
        .request(
            "GET",
            &format!("/api/clients/{id}/users"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200, "{users}");
    assert_eq!(users["items"][0]["id"], cu.id.as_str());
    let (s, _) = ctx
        .request("GET", &format!("/api/clients/{id}/users"), Some(&cu), None)
        .await;
    assert_eq!(s, 403);

    let (s, c) = ctx
        .request(
            "PUT",
            &format!("/api/clients/{id}"),
            Some(&admin),
            Some(json!({"name": "ACME S.A.", "description": "cliente clave"})),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(c["name"], "ACME S.A.");

    // Con usuarios → 409.
    let (s, _) = ctx
        .request("DELETE", &format!("/api/clients/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, 409);
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(&cu.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let stranger = other_org_admin(&ctx).await;
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/clients/{id}"),
            Some(&stranger),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/clients/{id}"), Some(&viewer), None)
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/clients/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, 204);
    assert_eq!(
        actions(&ctx, "client", &id).await,
        vec!["created", "updated", "deleted"]
    );
}

#[tokio::test]
async fn tags_crud_unique_and_colors() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;

    let (s, _) = ctx
        .request(
            "POST",
            "/api/tags",
            Some(&viewer),
            Some(json!({"name": "x"})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/tags",
            Some(&editor),
            Some(json!({"name": "x", "color": "red"})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, t) = ctx
        .request(
            "POST",
            "/api/tags",
            Some(&editor),
            Some(json!({"name": "Urgente", "color": "#FF0000"})),
        )
        .await;
    assert_eq!(s, 201, "{t}");
    assert_eq!(t["color"], "#ff0000");
    let id = t["id"].as_str().unwrap().to_owned();
    let (s, _) = ctx
        .request(
            "POST",
            "/api/tags",
            Some(&editor),
            Some(json!({"name": "urgente"})),
        )
        .await;
    assert_eq!(s, 409);
    let (s, t2) = ctx
        .request(
            "POST",
            "/api/tags",
            Some(&editor),
            Some(json!({"name": "Otra"})),
        )
        .await;
    assert_eq!(s, 201);
    assert_eq!(t2["color"], "#c2664a");

    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/tags/{id}"),
            Some(&editor),
            Some(json!({"name": "x"})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/tags/{id}"),
            Some(&admin),
            Some(json!({"name": "OTRA"})),
        )
        .await;
    assert_eq!(s, 409);
    let (s, t) = ctx
        .request(
            "PUT",
            &format!("/api/tags/{id}"),
            Some(&admin),
            Some(json!({"name": "Muy urgente", "color": "#00aa00"})),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(t["name"], "Muy urgente");

    let (s, list) = ctx.request("GET", "/api/tags", Some(&viewer), None).await;
    assert_eq!(s, 200);
    assert_eq!(len(&list), 2);

    // En uso → 409.
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes",
            Some(&editor),
            Some(json!({"title": "P", "tagIds": [id]})),
        )
        .await;
    assert_eq!(s, 201);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/tags/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, 409);
    let t2id = t2["id"].as_str().unwrap();
    let (s, _) = ctx
        .request("DELETE", &format!("/api/tags/{t2id}"), Some(&editor), None)
        .await;
    assert_eq!(s, 403);
    let stranger = other_org_admin(&ctx).await;
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/tags/{t2id}"),
            Some(&stranger),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/tags/{t2id}"), Some(&admin), None)
        .await;
    assert_eq!(s, 204);
    assert_eq!(actions(&ctx, "tag", &id).await, vec!["created", "updated"]);
    assert_eq!(actions(&ctx, "tag", t2id).await, vec!["created", "deleted"]);
}

#[tokio::test]
async fn org_nodes_tree_moves_cycles_and_user_links() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let editor = ctx.user("EDITOR", None).await;

    let post = |body: Value| {
        let ctx = &ctx;
        let admin = &admin;
        async move {
            let (s, v) = ctx
                .request("POST", "/api/org-nodes", Some(admin), Some(body))
                .await;
            assert_eq!(s, 201, "{v}");
            v["id"].as_str().unwrap().to_owned()
        }
    };
    let ceo = post(json!({"name": "Ana", "title": "Gerente general", "userId": admin.id})).await;
    let cto = post(json!({"name": "Beto", "title": "CTO", "parentId": ceo})).await;
    let dev = post(json!({"name": "Caro", "parentId": cto, "userId": viewer.id})).await;

    let (s, _) = ctx
        .request(
            "POST",
            "/api/org-nodes",
            Some(&editor),
            Some(json!({"name": "x"})),
        )
        .await;
    assert_eq!(s, 403);
    // Un usuario, un nodo.
    let (s, _) = ctx
        .request(
            "POST",
            "/api/org-nodes",
            Some(&admin),
            Some(json!({"name": "dup", "userId": viewer.id})),
        )
        .await;
    assert_eq!(s, 409);
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/org-nodes/{cto}"),
            Some(&admin),
            Some(json!({"name": "Beto", "userId": admin.id})),
        )
        .await;
    assert_eq!(s, 409);
    let (s, n) = ctx
        .request(
            "PUT",
            &format!("/api/org-nodes/{cto}"),
            Some(&admin),
            Some(json!({"name": "Beto", "title": "Director de tecnología", "userId": editor.id})),
        )
        .await;
    assert_eq!(s, 200, "{n}");
    assert_eq!(n["userName"], "Usuario EDITOR");

    let (s, list) = ctx
        .request("GET", "/api/org-nodes", Some(&viewer), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(len(&list), 3);

    // Ciclo: CEO bajo DEV (descendiente) o bajo sí mismo.
    for parent in [&dev, &ceo] {
        let (s, v) = ctx
            .request(
                "POST",
                &format!("/api/org-nodes/{ceo}/move"),
                Some(&admin),
                Some(json!({"parentId": parent})),
            )
            .await;
        assert_eq!(s, 400, "{v}");
    }
    // El trigger de BD también lo impide aunque se salte la app.
    let err = sqlx::query("UPDATE org_nodes SET parent_id = $1 WHERE id = $2")
        .bind(&dev)
        .bind(&ceo)
        .execute(&ctx.state.pool)
        .await
        .unwrap_err();
    assert!(err.to_string().contains("cycle"), "{err}");

    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/org-nodes/{dev}/move"),
            Some(&editor),
            Some(json!({"parentId": ceo})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, n) = ctx
        .request(
            "POST",
            &format!("/api/org-nodes/{dev}/move"),
            Some(&admin),
            Some(json!({"parentId": ceo, "position": 0})),
        )
        .await;
    assert_eq!(s, 200, "{n}");
    assert_eq!(n["parentId"], ceo.as_str());
    assert_eq!(n["position"], 0);

    // Borrar CTO: sin hijos ahora. Borrar CEO: sus hijos suben a la raíz.
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/org-nodes/{ceo}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 204);
    let (_, n) = ctx
        .request("GET", &format!("/api/org-nodes/{dev}"), Some(&viewer), None)
        .await;
    assert_eq!(n["parentId"], Value::Null);
    let stranger = other_org_admin(&ctx).await;
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/org-nodes/{dev}"),
            Some(&stranger),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/org-nodes/{dev}/move"),
            Some(&stranger),
            Some(json!({"parentId": null})),
        )
        .await;
    assert_eq!(s, 404);

    assert_eq!(
        actions(&ctx, "org_node", &ceo).await,
        vec!["created", "deleted"]
    );
    assert_eq!(
        actions(&ctx, "org_node", &dev).await,
        vec!["created", "moved", "moved"]
    );
    assert_eq!(
        actions(&ctx, "org_node", &cto).await,
        vec!["created", "updated", "moved"]
    );
}
