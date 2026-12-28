//! Bitácora: permisos, versiones, adjuntos y trazabilidad.
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, b'I', b'H', b'D', b'R',
];

async fn upload(ctx: &TestCtx, user: &TestUser) -> String {
    let boundary = "----kimeku-bitacora-test";
    let mut body = format!(
        "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"a.png\"\r\nContent-Type: image/png\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(PNG);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let resp = ctx
        .raw(
            Request::builder()
                .method("POST")
                .uri("/api/files")
                .header(
                    header::CONTENT_TYPE,
                    format!("multipart/form-data; boundary={boundary}"),
                )
                .header(header::COOKIE, &user.cookie)
                .header("x-csrf-token", &user.csrf)
                .body(Body::from(body))
                .unwrap(),
        )
        .await;
    assert_eq!(resp.status(), StatusCode::CREATED);
    let v: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap();
    v["id"].as_str().unwrap().to_owned()
}

async fn process(ctx: &TestCtx, title: &str, areas: &[&str]) -> String {
    let id: String =
        sqlx::query_scalar("INSERT INTO processes (org_id, title) VALUES ($1, $2) RETURNING id")
            .bind(&ctx.org_id)
            .bind(title)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    for a in areas {
        sqlx::query("INSERT INTO process_areas (process_id, area_id) VALUES ($1, $2)")
            .bind(&id)
            .bind(a)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    id
}

async fn area(ctx: &TestCtx) -> String {
    sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Área') RETURNING id")
        .bind(&ctx.org_id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
}

async fn foreign_admin(ctx: &TestCtx) -> TestUser {
    let org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', 'otra') RETURNING id",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, role) VALUES ($1, 'Ajeno', 'ajeno@otra.local', 'ADMIN') RETURNING id",
    )
    .bind(&org)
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

async fn activity_count(ctx: &TestCtx, id: &str, action: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'bitacora' AND entity_id = $1 AND action = $2",
    )
    .bind(id)
    .bind(action)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn access_control() {
    let Some(ctx) = test_support::setup().await else {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let p = process(&ctx, "Proceso", &[]).await;

    let (s, _) = ctx.request("GET", "/api/bitacora", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&viewer),
            Some(json!({ "title": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&client),
            Some(json!({ "title": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    let (s, v) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&ed),
            Some(json!({ "title": "  Registro  ", "description": "texto", "processIds": [p] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["title"], "Registro");
    assert_eq!(v["authorId"], ed.id);
    assert_eq!(v["version"], 1);
    assert_eq!(v["processes"][0]["id"], p);
    let id = v["id"].as_str().unwrap().to_owned();
    assert_eq!(activity_count(&ctx, &id, "created").await, 1);

    // Un VIEWER interno la ve; un CLIENT nunca.
    let (s, v) = ctx
        .request("GET", &format!("/api/bitacora/{id}"), Some(&viewer), None)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let (s, _) = ctx
        .request("GET", "/api/bitacora", Some(&client), None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx
        .request("GET", &format!("/api/bitacora/{id}"), Some(&client), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/activity"),
            Some(&client),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Otra organización: 404.
    let foreign = foreign_admin(&ctx).await;
    for (m, uri) in [
        ("GET", format!("/api/bitacora/{id}")),
        ("PATCH", format!("/api/bitacora/{id}")),
        ("DELETE", format!("/api/bitacora/{id}")),
        ("GET", format!("/api/bitacora/{id}/versions")),
    ] {
        let body = (m == "PATCH").then(|| json!({ "title": "hack" }));
        let (s, _) = ctx.request(m, &uri, Some(&foreign), body).await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{m} {uri}");
    }
    let (s, v) = ctx
        .request("GET", "/api/bitacora", Some(&foreign), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["items"].as_array().unwrap().len(), 0);

    // Validación.
    let (s, _) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&ed),
            Some(json!({ "title": "  " })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&ed),
            Some(json!({ "title": "x".repeat(201) })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&ed),
            Some(json!({ "title": "x", "processIds": ["no-existe"] })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn visibility_follows_linked_processes() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let member = ctx.user("EDITOR", None).await;
    let outsider = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let a = area(&ctx).await;
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&a)
        .bind(&member.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let open = process(&ctx, "Abierto", &[]).await;
    let restricted = process(&ctx, "Restringido", &[&a]).await;

    // El de fuera no puede vincular un proceso que no ve.
    let (s, _) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&outsider),
            Some(json!({ "title": "x", "processIds": [restricted] })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, v) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&member),
            Some(json!({ "title": "Mixta", "processIds": [open, restricted] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let mixed = v["id"].as_str().unwrap().to_owned();
    let (s, v) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&member),
            Some(json!({ "title": "Abierta", "processIds": [open] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let public = v["id"].as_str().unwrap().to_owned();

    let ids = |v: &Value| -> Vec<String> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (_, v) = ctx
        .request("GET", "/api/bitacora", Some(&outsider), None)
        .await;
    assert_eq!(ids(&v), vec![public.clone()]);
    let (_, v) = ctx
        .request("GET", "/api/bitacora", Some(&member), None)
        .await;
    assert_eq!(ids(&v), vec![public.clone(), mixed.clone()]);
    let (_, v) = ctx
        .request("GET", "/api/bitacora", Some(&admin), None)
        .await;
    assert_eq!(ids(&v).len(), 2);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{mixed}"),
            Some(&outsider),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Filtros y paginación.
    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora?processId={restricted}"),
            Some(&member),
            None,
        )
        .await;
    assert_eq!(ids(&v), vec![mixed.clone()]);
    let (_, v) = ctx
        .request("GET", "/api/bitacora?limit=1", Some(&member), None)
        .await;
    assert_eq!(ids(&v), vec![public.clone()]);
    let cursor = v["nextCursor"].as_str().unwrap().to_owned();
    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora?limit=1&cursor={cursor}"),
            Some(&member),
            None,
        )
        .await;
    assert_eq!(ids(&v), vec![mixed.clone()]);
    assert!(v["nextCursor"].is_null());
}

#[tokio::test]
async fn update_versions_and_attachments() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let author = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let p = process(&ctx, "Proceso", &[]).await;
    let f1 = upload(&ctx, &author).await;
    let (s, v) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&author),
            Some(json!({ "title": "Original", "processIds": [p], "fileIds": [f1] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_owned();
    assert_eq!(v["attachments"][0]["fileId"], f1);
    assert_eq!(v["attachments"][0]["url"], format!("/api/files/{f1}"));
    let status: String = sqlx::query_scalar("SELECT status FROM files WHERE id = $1")
        .bind(&f1)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(status, "attached");

    // Un EDITOR que no es el autor no puede editar.
    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/bitacora/{id}"),
            Some(&other),
            Some(json!({ "title": "Ajeno" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    // Ni adjuntar un archivo pendiente de otra persona.
    let foreign_file = upload(&ctx, &other).await;
    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/bitacora/{id}"),
            Some(&author),
            Some(json!({ "addFileIds": [foreign_file] })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&author),
            Some(json!({ "title": "x", "fileIds": [foreign_file] })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Nada quedó a medias.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM bitacoras")
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 1);
    let (s, _) = ctx
        .request(
            "PATCH",
            &format!("/api/bitacora/{id}"),
            Some(&author),
            Some(json!({})),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // El autor edita: se guarda la versión anterior.
    let f2 = upload(&ctx, &author).await;
    let (s, v) = ctx
        .request(
            "PATCH",
            &format!("/api/bitacora/{id}"),
            Some(&author),
            Some(json!({
                "title": "Editada",
                "description": "nueva",
                "addFileIds": [f2],
                "removeFileIds": [f1],
                "note": "corrección"
            })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["title"], "Editada");
    assert_eq!(v["description"], "nueva");
    assert_eq!(v["version"], 2);
    assert_eq!(v["versionsCount"], 1);
    let atts = v["attachments"].as_array().unwrap();
    assert_eq!(atts.len(), 1);
    assert_eq!(atts[0]["fileId"], f2);
    let gone: i64 = sqlx::query_scalar("SELECT count(*) FROM files WHERE id = $1")
        .bind(&f1)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(gone, 0);

    // El ADMIN también edita (y puede quitar la descripción).
    let (s, v) = ctx
        .request(
            "PATCH",
            &format!("/api/bitacora/{id}"),
            Some(&admin),
            Some(json!({ "description": "", "processIds": [] })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert!(v["description"].is_null());
    assert_eq!(v["processes"].as_array().unwrap().len(), 0);
    assert_eq!(v["version"], 3);

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/versions"),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let versions = v.as_array().unwrap();
    assert_eq!(versions.len(), 2);
    assert_eq!(versions[0]["version"], 2);
    assert_eq!(versions[0]["editedBy"], admin.id);
    assert_eq!(versions[1]["version"], 1);
    assert_eq!(versions[1]["editedBy"], author.id);
    assert_eq!(versions[1]["note"], "corrección");

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/versions/1"),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["data"]["title"], "Original");
    assert_eq!(v["data"]["processIds"][0], p);
    assert_eq!(v["data"]["attachments"][0]["fileId"], f1);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/versions/9"),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    assert_eq!(activity_count(&ctx, &id, "updated").await, 2);
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/activity"),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let actions: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, vec!["updated", "updated", "created"]);
    assert_eq!(v["items"][1]["reason"], "corrección");
    assert_eq!(v["items"][1]["before"]["title"], "Original");
    assert_eq!(v["items"][1]["after"]["title"], "Editada");
    assert_eq!(v["items"][2]["actorId"], author.id);
}

#[tokio::test]
async fn delete_requires_admin_and_removes_files() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let author = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let f = upload(&ctx, &author).await;
    let key: String = sqlx::query_scalar("SELECT storage_key FROM files WHERE id = $1")
        .bind(&f)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    let path = ctx.state.config.data_dir.join("files").join(key);
    let (s, v) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&author),
            Some(json!({ "title": "Borrar", "fileIds": [f] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_owned();

    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/bitacora/{id}"),
            Some(&author),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/bitacora/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = ctx
        .request("GET", &format!("/api/bitacora/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM files")
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    assert!(!path.exists());
    assert_eq!(activity_count(&ctx, &id, "deleted").await, 1);
}
