//! Portal de clientes: aislamiento entre clientes, campos mínimos y tiempo real (SSE).
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).

use std::time::Duration;

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use futures::StreamExt;
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

async fn ctx() -> Option<TestCtx> {
    let c = test_support::setup().await;
    if c.is_none() {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
    }
    c
}

async fn create(ctx: &TestCtx, u: &TestUser, body: Value) -> String {
    let (s, v) = ctx.request("POST", "/api/todos", Some(u), Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn internal_users_and_anonymous_cannot_use_portal() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    for path in [
        "/api/portal/todos",
        "/api/portal/processes",
        "/api/portal/stream",
        "/api/portal/todos/x",
    ] {
        let (s, _) = ctx.request("GET", path, None, None).await;
        assert_eq!(s, 401, "{path}");
        for u in [&admin, &editor] {
            let (s, _) = ctx.request("GET", path, Some(u), None).await;
            assert_eq!(s, 403, "{path}");
        }
    }
}

#[tokio::test]
async fn clients_only_see_their_visible_todos() {
    let Some(ctx) = ctx().await else { return };
    let owner = ctx.user("EDITOR", None).await;
    let a = ctx.client("Cliente A").await;
    let b = ctx.client("Cliente B").await;
    let ua = ctx.user("CLIENT", Some(&a)).await;
    let ub = ctx.user("CLIENT", Some(&b)).await;
    let area: String =
        sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Soporte') RETURNING id")
            .bind(&ctx.org_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&area)
        .bind(&owner.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    // Proceso interno (no compartido) vinculado a la actividad.
    let proc_id: String = sqlx::query_scalar(
        "INSERT INTO processes (org_id, title) VALUES ($1, 'Onboarding') RETURNING id",
    )
    .bind(&ctx.org_id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();

    let visible_a = create(
        &ctx,
        &owner,
        json!({"title": "Para A", "description": "detalle", "visibleToClient": true, "clientId": a, "processId": proc_id}),
    )
    .await;
    let hidden_a = create(&ctx, &owner, json!({"title": "Interna"})).await;
    let visible_b = create(
        &ctx,
        &owner,
        json!({"title": "Para B", "visibleToClient": true, "clientId": b}),
    )
    .await;
    let cancelled = create(
        &ctx,
        &owner,
        json!({"title": "Cancelada", "visibleToClient": true, "clientId": a}),
    )
    .await;
    ctx.request(
        "POST",
        &format!("/api/todos/{cancelled}/cancel"),
        Some(&owner),
        None,
    )
    .await;

    let (s, v) = ctx
        .request("GET", "/api/portal/todos", Some(&ua), None)
        .await;
    assert_eq!(s, 200, "{v}");
    let list = v.as_array().unwrap();
    assert_eq!(list.len(), 1, "{v}");
    let t = &list[0];
    assert_eq!(t["id"], visible_a);
    // El proceso es interno (no compartido con A): ni su título ni áreas internas.
    assert_eq!(t["processTitle"], Value::Null, "{t}");
    assert!(!v.to_string().contains("Onboarding"), "{v}");
    assert!(!v.to_string().contains("Soporte"), "{v}");
    let mut keys: Vec<&str> = t.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "completedAt",
            "description",
            "dueAt",
            "id",
            "processTitle",
            "status",
            "title"
        ],
        "solo campos mínimos"
    );
    // Si el proceso se comparte con A, A ve su título (y B sigue sin verlo).
    sqlx::query("INSERT INTO process_clients (process_id, client_id) VALUES ($1, $2)")
        .bind(&proc_id)
        .bind(&a)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/portal/todos/{visible_a}"),
            Some(&ua),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["processTitle"], "Onboarding");
    assert!(v.get("areaNames").is_none());

    let (s, v) = ctx
        .request("GET", "/api/portal/todos", Some(&ub), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["id"], visible_b);

    for (u, id, expected) in [
        (&ua, &visible_a, 200),
        (&ua, &visible_b, 404),
        (&ua, &hidden_a, 404),
        (&ub, &visible_a, 404),
    ] {
        let (s, _) = ctx
            .request("GET", &format!("/api/portal/todos/{id}"), Some(u), None)
            .await;
        assert_eq!(s, expected);
    }
    // El cliente tampoco entra por las rutas internas.
    let (s, _) = ctx
        .request("GET", &format!("/api/todos/{visible_a}"), Some(&ua), None)
        .await;
    assert_eq!(s, 403);
}

#[tokio::test]
async fn shared_processes_only() {
    let Some(ctx) = ctx().await else { return };
    let a = ctx.client("A").await;
    let b = ctx.client("B").await;
    let ua = ctx.user("CLIENT", Some(&a)).await;
    let mut ids = Vec::new();
    for title in ["Compartido A", "Compartido B", "Interno"] {
        let id: String = sqlx::query_scalar("INSERT INTO processes (org_id, title, description) VALUES ($1, $2, 'desc') RETURNING id")
            .bind(&ctx.org_id)
            .bind(title)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
        ids.push(id);
    }
    for (pid, cid) in [(&ids[0], &a), (&ids[1], &b)] {
        sqlx::query("INSERT INTO process_clients VALUES ($1, $2)")
            .bind(pid)
            .bind(cid)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    let (s, v) = ctx
        .request("GET", "/api/portal/processes", Some(&ua), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(
        v,
        json!([{"id": ids[0], "title": "Compartido A", "description": "desc"}])
    );
}

/// Lee eventos SSE hasta encontrar `event: <name>` o agotar el tiempo.
async fn next_event(
    body: &mut (impl futures::Stream<Item = Result<axum::body::Bytes, axum::Error>> + Unpin),
    buf: &mut String,
    name: &str,
    wait: Duration,
) -> Option<Value> {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        while let Some(pos) = buf.find("\n\n") {
            let frame: String = buf.drain(..pos + 2).collect();
            let mut ev = None;
            let mut data = String::new();
            for line in frame.lines() {
                if let Some(e) = line.strip_prefix("event:") {
                    ev = Some(e.trim().to_string());
                } else if let Some(d) = line.strip_prefix("data:") {
                    data.push_str(d.trim());
                }
            }
            if ev.as_deref() == Some(name) {
                return Some(serde_json::from_str(&data).unwrap_or(Value::Null));
            }
        }
        let chunk = tokio::time::timeout_at(deadline, body.next())
            .await
            .ok()??
            .ok()?;
        buf.push_str(&String::from_utf8_lossy(&chunk));
    }
}

async fn open_stream(
    ctx: &TestCtx,
    u: &TestUser,
) -> impl futures::Stream<Item = Result<axum::body::Bytes, axum::Error>> + Unpin {
    let req = Request::builder()
        .uri("/api/portal/stream")
        .header(header::COOKIE, &u.cookie)
        .body(Body::empty())
        .unwrap();
    let resp = ctx.raw(req).await;
    assert_eq!(resp.status(), 200);
    assert_eq!(resp.headers()[header::CONTENT_TYPE], "text/event-stream");
    resp.into_body().into_data_stream()
}

#[tokio::test]
async fn sse_receives_upsert_and_delete_for_own_client_only() {
    let Some(ctx) = ctx().await else { return };
    let owner = ctx.user("EDITOR", None).await;
    let a = ctx.client("A").await;
    let b = ctx.client("B").await;
    let ua = ctx.user("CLIENT", Some(&a)).await;
    let ub = ctx.user("CLIENT", Some(&b)).await;
    let id = create(&ctx, &owner, json!({"title": "Privada al inicio"})).await;

    let mut sa = open_stream(&ctx, &ua).await;
    let mut sb = open_stream(&ctx, &ub).await;
    let (mut ba, mut bb) = (String::new(), String::new());
    assert!(
        next_event(&mut sa, &mut ba, "ready", Duration::from_secs(5))
            .await
            .is_some()
    );
    assert!(
        next_event(&mut sb, &mut bb, "ready", Duration::from_secs(5))
            .await
            .is_some()
    );

    // Se hace visible para A.
    let (s, v) = ctx
        .request(
            "PATCH",
            &format!("/api/todos/{id}"),
            Some(&owner),
            Some(json!({"visibleToClient": true, "clientId": a})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let ev = next_event(&mut sa, &mut ba, "todo:upsert", Duration::from_secs(10))
        .await
        .expect("A recibe el upsert");
    assert_eq!(ev["type"], "todo:upsert");
    assert_eq!(ev["todo"]["id"], id);
    assert_eq!(ev["todo"]["title"], "Privada al inicio");
    assert!(ev["todo"].get("ownerId").is_none());

    // Un cambio de estado también llega.
    ctx.request(
        "POST",
        &format!("/api/todos/{id}/start"),
        Some(&owner),
        None,
    )
    .await;
    let ev = next_event(&mut sa, &mut ba, "todo:upsert", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(ev["todo"]["status"], "IN_PROGRESS");

    // Pasa a B: A recibe delete, B recibe upsert.
    ctx.request(
        "PATCH",
        &format!("/api/todos/{id}"),
        Some(&owner),
        Some(json!({"clientId": b})),
    )
    .await;
    let ev = next_event(&mut sa, &mut ba, "todo:delete", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(ev, json!({"type": "todo:delete", "id": id}));
    let ev = next_event(&mut sb, &mut bb, "todo:upsert", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(ev["todo"]["id"], id);
    // B nunca recibió los eventos de A (solo el suyo).
    assert!(!bb.contains("todo:"), "{bb}");

    // Borrado: B recibe delete; A no recibe nada más.
    ctx.request("DELETE", &format!("/api/todos/{id}"), Some(&owner), None)
        .await;
    let ev = next_event(&mut sb, &mut bb, "todo:delete", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(ev["id"], id);
    assert!(
        next_event(&mut sa, &mut ba, "todo:upsert", Duration::from_millis(800))
            .await
            .is_none()
    );
}

#[tokio::test]
async fn notify_is_transactional_and_filtered() {
    let Some(ctx) = ctx().await else { return };
    let owner = ctx.user("EDITOR", None).await;
    let a = ctx.client("A").await;
    let ua = ctx.user("CLIENT", Some(&a)).await;
    let mut sa = open_stream(&ctx, &ua).await;
    let mut ba = String::new();
    assert!(
        next_event(&mut sa, &mut ba, "ready", Duration::from_secs(5))
            .await
            .is_some()
    );

    // Una creación inválida (se revierte) no notifica nada.
    let (s, _) = ctx
        .request("POST", "/api/todos", Some(&owner), Some(json!({"title": "x", "visibleToClient": true, "clientId": a, "tagIds": ["no-existe"]})))
        .await;
    assert_eq!(s, 400);
    // Un aviso forjado directamente en el canal para un todo no visible no filtra datos:
    // el SSE recarga con autorización y responde delete.
    let hidden = create(&ctx, &owner, json!({"title": "Secreta"})).await;
    let payload = json!({"orgId": ctx.org_id, "clientId": a, "type": "todo:upsert", "id": hidden})
        .to_string();
    sqlx::query("SELECT pg_notify('kimeku_portal', $1)")
        .bind(payload)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let ev = next_event(&mut sa, &mut ba, "todo:delete", Duration::from_secs(10))
        .await
        .unwrap();
    assert_eq!(ev["id"], hidden);
    assert!(!ba.contains("Secreta"));
    assert!(!ba.contains("todo:upsert"));
}

/// Espera a que el stream termine (`true`) o a que se agote el tiempo (`false`).
async fn stream_ends(
    body: &mut (impl futures::Stream<Item = Result<axum::body::Bytes, axum::Error>> + Unpin),
    buf: &mut String,
    wait: Duration,
) -> bool {
    let deadline = tokio::time::Instant::now() + wait;
    loop {
        match tokio::time::timeout_at(deadline, body.next()).await {
            Err(_) => return false,
            Ok(None) | Ok(Some(Err(_))) => return true,
            Ok(Some(Ok(chunk))) => buf.push_str(&String::from_utf8_lossy(&chunk)),
        }
    }
}

/// Provoca un aviso para el cliente (un upsert de una actividad visible para él).
async fn poke(ctx: &TestCtx, owner: &TestUser, client: &str) {
    let (s, v) = ctx
        .request(
            "POST",
            "/api/todos",
            Some(owner),
            Some(json!({"title": "aviso", "visibleToClient": true, "clientId": client})),
        )
        .await;
    assert_eq!(s, 201, "{v}");
}

#[tokio::test]
async fn sse_ends_when_principal_is_no_longer_valid() {
    let Some(ctx) = ctx().await else { return };
    let owner = ctx.user("EDITOR", None).await;
    let a = ctx.client("A").await;
    let b = ctx.client("B").await;

    // (descripción, cambio que invalida al usuario)
    let cases: [(&str, &str); 4] = [
        (
            "logout",
            "UPDATE sessions SET revoked_at = now() WHERE user_id = $1",
        ),
        (
            "deshabilitado",
            "UPDATE users SET disabled_at = now() WHERE id = $1",
        ),
        (
            "cambio de cliente",
            "UPDATE users SET client_id = $2 WHERE id = $1",
        ),
        (
            "cambio de rol",
            "UPDATE users SET role = 'VIEWER', client_id = NULL WHERE id = $1",
        ),
    ];
    for (what, sql) in cases {
        let ua = ctx.user("CLIENT", Some(&a)).await;
        let mut sa = open_stream(&ctx, &ua).await;
        let mut ba = String::new();
        assert!(
            next_event(&mut sa, &mut ba, "ready", Duration::from_secs(5))
                .await
                .is_some()
        );
        // Válido: recibe el aviso.
        poke(&ctx, &owner, &a).await;
        assert!(
            next_event(&mut sa, &mut ba, "todo:upsert", Duration::from_secs(10))
                .await
                .is_some(),
            "{what}: antes del cambio"
        );
        sqlx::query(sql)
            .bind(&ua.id)
            .bind(&b)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
        ba.clear();
        poke(&ctx, &owner, &a).await;
        assert!(
            stream_ends(&mut sa, &mut ba, Duration::from_secs(10)).await,
            "{what}: el stream debe terminar"
        );
        assert!(!ba.contains("todo:upsert"), "{what}: {ba}");
    }
}

#[tokio::test]
async fn sse_streams_per_user_are_capped() {
    let Some(ctx) = ctx().await else { return };
    let a = ctx.client("A").await;
    let ua = ctx.user("CLIENT", Some(&a)).await;
    let other = ctx.user("CLIENT", Some(&a)).await;
    let mut open = Vec::new();
    for _ in 0..kimeku_server::routes::portal::MAX_STREAMS_PER_USER {
        open.push(open_stream(&ctx, &ua).await);
    }
    let req = || {
        Request::builder()
            .uri("/api/portal/stream")
            .header(header::COOKIE, &ua.cookie)
            .body(Body::empty())
            .unwrap()
    };
    assert_eq!(ctx.raw(req()).await.status(), StatusCode::TOO_MANY_REQUESTS);
    // Otro usuario no se ve afectado.
    let _o = open_stream(&ctx, &other).await;
    // Al cerrar uno, se libera la plaza.
    drop(open.pop());
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(ctx.raw(req()).await.status(), StatusCode::OK);
}
