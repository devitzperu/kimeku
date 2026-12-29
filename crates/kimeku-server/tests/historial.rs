//! Historial: creación desde un proceso, transiciones, comentarios, adjuntos y trazabilidad.
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, b'I', b'H', b'D', b'R',
];

async fn upload(ctx: &TestCtx, user: &TestUser) -> String {
    let boundary = "----kimeku-historial-test";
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

async fn process(
    ctx: &TestCtx,
    title: &str,
    parent: Option<&str>,
    position: i32,
    areas: &[&str],
    clients: &[&str],
) -> String {
    let id: String = sqlx::query_scalar(
        "INSERT INTO processes (org_id, title, parent_id, position, version) VALUES ($1, $2, $3, $4, 3) RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(title)
    .bind(parent)
    .bind(position)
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
    for c in clients {
        sqlx::query("INSERT INTO process_clients (process_id, client_id) VALUES ($1, $2)")
            .bind(&id)
            .bind(c)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    id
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

fn step_id(v: &Value, i: usize) -> String {
    v["steps"][i]["id"].as_str().unwrap().to_owned()
}

async fn create(ctx: &TestCtx, user: &TestUser, process_id: &str) -> Value {
    let (s, v) = ctx
        .request(
            "POST",
            "/api/historial",
            Some(user),
            Some(json!({ "processId": process_id, "title": "Ejecución", "notes": "inicio" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v
}

#[tokio::test]
async fn create_uses_direct_children_as_steps() {
    let Some(ctx) = test_support::setup().await else {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let root = process(&ctx, "Raíz", None, 0, &[], &[&c]).await;
    let b = process(&ctx, "Paso B", Some(&root), 2, &[], &[]).await;
    let a = process(&ctx, "Paso A", Some(&root), 1, &[], &[]).await;
    let _grandchild = process(&ctx, "Nieto", Some(&a), 0, &[], &[]).await;
    let leaf = process(&ctx, "Hoja", None, 0, &[], &[]).await;

    let (s, _) = ctx
        .request(
            "POST",
            "/api/historial",
            None,
            Some(json!({ "processId": root, "title": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    for u in [&viewer, &client] {
        let (s, _) = ctx
            .request(
                "POST",
                "/api/historial",
                Some(u),
                Some(json!({ "processId": root, "title": "x" })),
            )
            .await;
        assert_eq!(s, StatusCode::FORBIDDEN);
    }
    let (s, _) = ctx
        .request(
            "POST",
            "/api/historial",
            Some(&ed),
            Some(json!({ "processId": "no-existe", "title": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let v = create(&ctx, &ed, &root).await;
    assert_eq!(v["status"], "PENDING");
    assert_eq!(v["ownerId"], ed.id);
    assert_eq!(v["processVersion"], 3);
    assert_eq!(v["notes"], "inicio");
    assert_eq!(v["stepsTotal"], 2);
    let steps = v["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 2);
    assert_eq!(steps[0]["processId"], a);
    assert_eq!(steps[0]["processTitle"], "Paso A");
    assert_eq!(steps[1]["processId"], b);
    assert_eq!(steps[0]["status"], "PENDING");

    let v = create(&ctx, &ed, &leaf).await;
    let steps = v["steps"].as_array().unwrap();
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0]["processId"], leaf);
    let id = v["id"].as_str().unwrap();
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'historial' AND entity_id = $1 AND action = 'created'",
    )
    .bind(id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 1);

    // Interno: lo ve un VIEWER; nunca un CLIENT (aunque el proceso esté compartido).
    let (s, _) = ctx
        .request("GET", &format!("/api/historial/{id}"), Some(&viewer), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, _) = ctx
        .request("GET", &format!("/api/historial/{id}"), Some(&client), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = ctx
        .request("GET", "/api/historial", Some(&client), None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn step_transitions_are_validated_and_traced() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let owner = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let root = process(&ctx, "Raíz", None, 0, &[], &[]).await;
    for i in 0..3 {
        process(&ctx, &format!("Paso {i}"), Some(&root), i, &[], &[]).await;
    }
    let v = create(&ctx, &owner, &root).await;
    let id = v["id"].as_str().unwrap().to_owned();
    let (s0, s1, s2) = (step_id(&v, 0), step_id(&v, 1), step_id(&v, 2));

    // No se termina un paso no iniciado.
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s0}/finish"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
    // Solo el dueño o un ADMIN avanza pasos.
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s0}/start"),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);

    // Iniciar el primer paso inicia el historial.
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s0}/start"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "IN_PROGRESS");
    assert!(v["startedAt"].is_string());
    assert_eq!(v["steps"][0]["status"], "IN_PROGRESS");
    assert!(v["steps"][0]["startedAt"].as_str().unwrap().ends_with('Z'));
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s0}/start"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/{id}/start"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s0}/finish"),
            Some(&owner),
            Some(json!({ "notes": "hecho" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["steps"][0]["status"], "COMPLETED");
    assert_eq!(v["steps"][0]["notes"], "hecho");
    assert_eq!(v["status"], "IN_PROGRESS");
    assert_eq!(v["stepsDone"], 1);

    // El ADMIN también puede; omitir desde PENDING es válido.
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s1}/skip"),
            Some(&admin),
            Some(json!({ "notes": "no aplica" })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["steps"][1]["status"], "SKIPPED");
    assert_eq!(v["status"], "IN_PROGRESS");

    // Último paso terminado → historial COMPLETED.
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s2}/start"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s2}/finish"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "COMPLETED");
    assert!(v["finishedAt"].is_string());

    // Con el historial terminado no se tocan pasos ni se cancela.
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{s1}/start"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/{id}/cancel"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/{id}/finish"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/historial/{id}/activity"),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    let mut actions: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    actions.reverse();
    assert_eq!(
        actions,
        vec![
            "created",
            "step_started",
            "started",
            "step_completed",
            "step_skipped",
            "step_started",
            "step_completed",
            "completed"
        ]
    );
    let skipped = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["action"] == "step_skipped")
        .unwrap();
    assert_eq!(skipped["actorId"], admin.id);
    assert_eq!(skipped["reason"], "no aplica");
    assert_eq!(skipped["after"]["stepId"], s1);
}

#[tokio::test]
async fn historial_lifecycle_cancel_and_delete() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let owner = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let p = process(&ctx, "P", None, 0, &[], &[]).await;
    let v = create(&ctx, &owner, &p).await;
    let id = v["id"].as_str().unwrap().to_owned();

    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/{id}/finish"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/{id}/start"),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/{id}/start"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "IN_PROGRESS");
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/{id}/cancel"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "CANCELLED");
    let sid = step_id(&v, 0);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{sid}/start"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    // Listado con filtros.
    let v2 = create(&ctx, &other, &p).await;
    let id2 = v2["id"].as_str().unwrap().to_owned();
    let ids = |v: &Value| -> Vec<String> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let (_, v) = ctx
        .request("GET", "/api/historial?status=CANCELLED", Some(&other), None)
        .await;
    assert_eq!(ids(&v), vec![id.clone()]);
    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/historial?ownerId={}", other.id),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(ids(&v), vec![id2.clone()]);
    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/historial?processId={p}"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(ids(&v), vec![id2.clone(), id.clone()]);
    let (s, _) = ctx
        .request("GET", "/api/historial?status=OTRO", Some(&owner), None)
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (_, v) = ctx
        .request("GET", "/api/historial?limit=1", Some(&owner), None)
        .await;
    assert_eq!(ids(&v), vec![id2.clone()]);
    let cursor = v["nextCursor"].as_str().unwrap().to_owned();
    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/historial?limit=1&cursor={cursor}"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(ids(&v), vec![id.clone()]);

    // Borrar: solo ADMIN.
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/historial/{id}"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/historial/{id}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    let (s, _) = ctx
        .request("GET", &format!("/api/historial/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'historial' AND entity_id = $1 AND action = 'deleted'",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn comments_and_attachments() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let owner = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let p = process(&ctx, "P", None, 0, &[], &[&c]).await;
    let v = create(&ctx, &owner, &p).await;
    let id = v["id"].as_str().unwrap().to_owned();
    let sid = step_id(&v, 0);
    let uri = format!("/api/historial/steps/{sid}/comments");

    // CLIENT nunca comenta (ni siquiera ve el paso); VIEWER no tiene permiso.
    let (s, _) = ctx
        .request(
            "POST",
            &uri,
            Some(&client),
            Some(json!({ "content": "hola" })),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = ctx
        .request(
            "POST",
            &uri,
            Some(&viewer),
            Some(json!({ "content": "hola" })),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx
        .request("POST", &uri, None, Some(json!({ "content": "hola" })))
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = ctx
        .request(
            "POST",
            &uri,
            Some(&other),
            Some(json!({ "content": "   " })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            &uri,
            Some(&other),
            Some(json!({ "content": "x".repeat(5001) })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    // Un EDITOR que ve el historial (no hace falta ser el dueño) comenta.
    let (s, v) = ctx
        .request(
            "POST",
            &uri,
            Some(&other),
            Some(json!({ "content": "revisado" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["authorId"], other.id);
    assert_eq!(v["content"], "revisado");
    let foreign = foreign_admin(&ctx).await;
    let (s, _) = ctx
        .request(
            "POST",
            &uri,
            Some(&foreign),
            Some(json!({ "content": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Adjuntos: solo pendientes propios.
    let att_uri = format!("/api/historial/steps/{sid}/attachments");
    let mine = upload(&ctx, &other).await;
    let theirs = upload(&ctx, &owner).await;
    let (s, _) = ctx
        .request(
            "POST",
            &att_uri,
            Some(&other),
            Some(json!({ "fileIds": [theirs] })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            &att_uri,
            Some(&client),
            Some(json!({ "fileIds": [mine] })),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, v) = ctx
        .request(
            "POST",
            &att_uri,
            Some(&other),
            Some(json!({ "fileIds": [mine] })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v[0]["fileId"], mine);
    // No se puede adjuntar dos veces.
    let (s, _) = ctx
        .request(
            "POST",
            &att_uri,
            Some(&other),
            Some(json!({ "fileIds": [mine] })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let (s, v) = ctx
        .request("GET", &format!("/api/historial/{id}"), Some(&viewer), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["steps"][0]["comments"][0]["content"], "revisado");
    assert_eq!(v["steps"][0]["comments"][0]["authorName"], "Usuario EDITOR");
    assert_eq!(v["steps"][0]["attachments"][0]["fileId"], mine);

    // El archivo del paso: lo descargan los internos que ven el historial, nunca un CLIENT.
    let get = |u: &TestUser| {
        Request::builder()
            .uri(format!("/api/files/{mine}"))
            .header(header::COOKIE, &u.cookie)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(ctx.raw(get(&viewer)).await.status(), StatusCode::OK);
    assert_eq!(ctx.raw(get(&client)).await.status(), StatusCode::NOT_FOUND);

    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/historial/{id}/activity"),
            Some(&owner),
            None,
        )
        .await;
    let actions: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["action"].as_str().unwrap())
        .collect();
    assert_eq!(actions, vec!["step_attached", "step_commented", "created"]);
}

#[tokio::test]
async fn area_restricted_process_hides_historial() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let member = ctx.user("EDITOR", None).await;
    let outsider = ctx.user("EDITOR", None).await;
    let a: String =
        sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Área') RETURNING id")
            .bind(&ctx.org_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&a)
        .bind(&member.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let p = process(&ctx, "Restringido", None, 0, &[&a], &[]).await;
    let (s, _) = ctx
        .request(
            "POST",
            "/api/historial",
            Some(&outsider),
            Some(json!({ "processId": p, "title": "x" })),
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let v = create(&ctx, &member, &p).await;
    let id = v["id"].as_str().unwrap();
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/historial/{id}"),
            Some(&outsider),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, v) = ctx
        .request("GET", "/api/historial", Some(&outsider), None)
        .await;
    assert_eq!(v["items"].as_array().unwrap().len(), 0);
    let (_, v) = ctx
        .request("GET", "/api/historial", Some(&member), None)
        .await;
    assert_eq!(v["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn steps_of_unreadable_processes_are_hidden() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let member = ctx.user("EDITOR", None).await;
    let outsider = ctx.user("EDITOR", None).await;
    let a: String =
        sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Secreta') RETURNING id")
            .bind(&ctx.org_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&a)
        .bind(&member.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let parent = process(&ctx, "Padre", None, 0, &[], &[]).await;
    process(&ctx, "Paso público", Some(&parent), 0, &[], &[]).await;
    process(&ctx, "Paso confidencial", Some(&parent), 1, &[&a], &[]).await;
    let v = create(&ctx, &member, &parent).await;
    let id = v["id"].as_str().unwrap().to_string();
    let steps = v["steps"].as_array().unwrap().clone();
    assert_eq!(steps.len(), 2);
    let hidden_step = steps[1]["id"].as_str().unwrap().to_string();
    assert_eq!(steps[1]["processTitle"], "Paso confidencial");
    let file = upload(&ctx, &member).await;
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{hidden_step}/attachments"),
            Some(&member),
            Some(json!({ "fileIds": [file] })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");

    // Quien no ve el proceso del paso: título oculto y sin adjuntos.
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/historial/{id}"),
            Some(&outsider),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let steps = v["steps"].as_array().unwrap();
    assert_eq!(steps[0]["processTitle"], "Paso público");
    assert_eq!(steps[1]["processTitle"], "(sin acceso)");
    assert!(steps[1]["attachments"].as_array().unwrap().is_empty());
    assert!(!v.to_string().contains("confidencial"), "{v}");
    // Tampoco puede adjuntar a ese paso.
    let file2 = upload(&ctx, &outsider).await;
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{hidden_step}/attachments"),
            Some(&outsider),
            Some(json!({ "fileIds": [file2] })),
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // Quien sí lo ve, lo ve completo.
    let (_, v) = ctx
        .request("GET", &format!("/api/historial/{id}"), Some(&member), None)
        .await;
    let steps = v["steps"].as_array().unwrap();
    assert_eq!(steps[1]["processTitle"], "Paso confidencial");
    assert_eq!(steps[1]["attachments"].as_array().unwrap().len(), 1);
}
