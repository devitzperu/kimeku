//! Actividades (todos), alarmas Web Push y suscripciones push.
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).

use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

async fn ctx() -> Option<TestCtx> {
    let c = test_support::setup().await;
    if c.is_none() {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
    }
    c
}

async fn org_node(ctx: &TestCtx, user_id: &str, parent: Option<&str>) -> String {
    sqlx::query_scalar(
        "INSERT INTO org_nodes (org_id, name, parent_id, user_id) VALUES ($1, 'n', $2, $3) RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(parent)
    .bind(user_id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap()
}

async fn process(ctx: &TestCtx, title: &str, area: Option<&str>) -> String {
    let id: String =
        sqlx::query_scalar("INSERT INTO processes (org_id, title) VALUES ($1, $2) RETURNING id")
            .bind(&ctx.org_id)
            .bind(title)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    if let Some(a) = area {
        sqlx::query("INSERT INTO process_areas (process_id, area_id) VALUES ($1, $2)")
            .bind(&id)
            .bind(a)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    id
}

async fn area(ctx: &TestCtx, name: &str) -> String {
    sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, $2) RETURNING id")
        .bind(&ctx.org_id)
        .bind(name)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
}

async fn tag(ctx: &TestCtx, org: &str, name: &str) -> String {
    sqlx::query_scalar("INSERT INTO tags (org_id, name) VALUES ($1, $2) RETURNING id")
        .bind(org)
        .bind(name)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
}

/// Otra organización con un usuario y su sesión.
async fn other_org_user(ctx: &TestCtx, role: &str) -> (String, TestUser) {
    let org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', 'otra') RETURNING id",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, role) VALUES ($1, 'Ajeno', 'ajeno@otra.local', $2) RETURNING id",
    )
    .bind(&org)
    .bind(role)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let (token, csrf) = kimeku_server::auth::session::create(&ctx.state, &id, None, None)
        .await
        .unwrap();
    (
        org,
        TestUser {
            id,
            cookie: format!("{}={token}", kimeku_server::auth::SESSION_COOKIE),
            csrf,
        },
    )
}

async fn activity_count(ctx: &TestCtx, entity_id: &str, action: &str) -> i64 {
    sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'todo' AND entity_id = $1 AND action = $2",
    )
    .bind(entity_id)
    .bind(action)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap()
}

async fn create(ctx: &TestCtx, u: &TestUser, body: Value) -> Value {
    let (s, v) = ctx.request("POST", "/api/todos", Some(u), Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v
}

#[tokio::test]
async fn anonymous_and_client_are_rejected() {
    let Some(ctx) = ctx().await else { return };
    let (s, _) = ctx.request("GET", "/api/todos", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = ctx
        .request("POST", "/api/todos", None, Some(json!({"title": "x"})))
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = ctx.request("GET", "/api/todos/team", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // Documentadas en OpenAPI.
    let (_, doc) = ctx.request("GET", "/api/openapi.json", None, None).await;
    for path in [
        "/api/todos",
        "/api/todos/quick",
        "/api/todos/team",
        "/api/todos/{id}",
        "/api/todos/{id}/events",
        "/api/todos/{id}/{action}",
        "/api/push/vapid-public-key",
        "/api/push/subscriptions",
        "/api/portal/todos",
        "/api/portal/todos/{id}",
        "/api/portal/processes",
        "/api/portal/stream",
        "/api/search",
    ] {
        assert!(doc["paths"][path].is_object(), "{path} no está en OpenAPI");
    }

    let client = ctx.client("Cliente").await;
    let cu = ctx.user("CLIENT", Some(&client)).await;
    let (s, _) = ctx.request("GET", "/api/todos", Some(&cu), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/todos/quick",
            Some(&cu),
            Some(json!({"title": "x"})),
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn create_get_list_and_traceability() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("VIEWER", None).await;
    let client = ctx.client("ACME").await;
    let proc_id = process(&ctx, "Compras", None).await;
    let t1 = tag(&ctx, &ctx.org_id, "urgente").await;
    let v = create(
        &ctx,
        &u,
        json!({
            "title": "  Llamar al proveedor  ",
            "description": "Confirmar fechas",
            "priority": 2,
            "dueAt": "2030-01-10T09:00:00Z",
            "alarmAt": "2030-01-10T08:30:00Z",
            "processId": proc_id,
            "tagIds": [t1, t1],
            "visibleToClient": true,
            "clientId": client,
        }),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    assert_eq!(v["title"], "Llamar al proveedor");
    assert_eq!(v["status"], "PENDING");
    assert_eq!(v["processTitle"], "Compras");
    assert_eq!(v["clientName"], "ACME");
    assert_eq!(v["tags"].as_array().unwrap().len(), 1);
    assert_eq!(v["dueAt"], "2030-01-10T09:00:00Z");
    assert_eq!(v["ownerId"], u.id);

    let (s, g) = ctx
        .request("GET", &format!("/api/todos/{id}"), Some(&u), None)
        .await;
    assert_eq!(s, 200, "{g}");
    assert_eq!(g["id"], id);

    // filtros
    ctx.request(
        "POST",
        "/api/todos/quick",
        Some(&u),
        Some(json!({"title": "Sin fecha"})),
    )
    .await;
    let (s, l) = ctx.request("GET", "/api/todos", Some(&u), None).await;
    assert_eq!(s, 200, "{l}");
    assert_eq!(l["items"].as_array().unwrap().len(), 2);
    let (_, l) = ctx
        .request("GET", &format!("/api/todos?tagId={t1}"), Some(&u), None)
        .await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    let (_, l) = ctx
        .request(
            "GET",
            &format!("/api/todos?processId={proc_id}"),
            Some(&u),
            None,
        )
        .await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    let (_, l) = ctx
        .request(
            "GET",
            "/api/todos?dueFrom=2030-01-01T00:00:00Z&dueTo=2030-02-01T00:00:00Z",
            Some(&u),
            None,
        )
        .await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    let (_, l) = ctx
        .request("GET", "/api/todos?status=COMPLETED", Some(&u), None)
        .await;
    assert_eq!(l["items"].as_array().unwrap().len(), 0);
    let (s, _) = ctx
        .request("GET", "/api/todos?status=FOO", Some(&u), None)
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request("GET", "/api/todos?dueFrom=ayer", Some(&u), None)
        .await;
    assert_eq!(s, 400);

    assert_eq!(activity_count(&ctx, &id, "created").await, 1);
    let (s, ev) = ctx
        .request("GET", &format!("/api/todos/{id}/events"), Some(&u), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(ev[0]["type"], "CREATED");
    assert_eq!(ev[0]["actor"]["id"], u.id);
}

#[tokio::test]
async fn validation_errors() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("EDITOR", None).await;
    let restricted_area = area(&ctx, "Finanzas").await;
    let hidden = process(&ctx, "Secreto", Some(&restricted_area)).await;
    let (other_org, _) = other_org_user(&ctx, "EDITOR").await;
    let foreign_tag = tag(&ctx, &other_org, "ajena").await;
    let foreign_client: String =
        sqlx::query_scalar("INSERT INTO clients (org_id, name) VALUES ($1, 'X') RETURNING id")
            .bind(&other_org)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    let cases = [
        json!({"title": "   "}),
        json!({"title": "x".repeat(201)}),
        json!({"title": "ok", "description": "d".repeat(10_001)}),
        json!({"title": "ok", "priority": 3}),
        json!({"title": "ok", "rrule": "FREQ=NUNCA"}),
        json!({"title": "ok", "rrule": "FREQ=MINUTELY"}),
        json!({"title": "ok", "rrule": format!("FREQ=DAILY;{}", "X".repeat(600))}),
        json!({"title": "ok", "visibleToClient": true}),
        json!({"title": "ok", "processId": hidden}),
        json!({"title": "ok", "processId": "no-existe"}),
        json!({"title": "ok", "tagIds": [foreign_tag]}),
        json!({"title": "ok", "visibleToClient": true, "clientId": foreign_client}),
    ];
    for body in cases {
        let (s, v) = ctx
            .request("POST", "/api/todos", Some(&u), Some(body.clone()))
            .await;
        assert_eq!(s, 400, "{body} -> {v}");
    }
    let (s, _) = ctx
        .request(
            "POST",
            "/api/todos",
            Some(&u),
            Some(json!({"title": "ok", "campoRaro": 1})),
        )
        .await;
    assert!(s.is_client_error());
    // Un proceso visible para quien lo creó aunque tenga áreas.
    let mine: String = sqlx::query_scalar(
        "INSERT INTO processes (org_id, title, created_by) VALUES ($1, 'Mío', $2) RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(&u.id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    sqlx::query("INSERT INTO process_areas VALUES ($1, $2)")
        .bind(&mine)
        .bind(&restricted_area)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    create(
        &ctx,
        &u,
        json!({"title": "ok", "processId": mine, "rrule": "RRULE:FREQ=WEEKLY;BYDAY=MO"}),
    )
    .await;
}

#[tokio::test]
async fn ownership_superiors_and_other_orgs() {
    let Some(ctx) = ctx().await else { return };
    let boss = ctx.user("VIEWER", None).await;
    let worker = ctx.user("VIEWER", None).await;
    let stranger = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let boss_node = org_node(&ctx, &boss.id, None).await;
    org_node(&ctx, &worker.id, Some(&boss_node)).await;
    let (_, foreign) = other_org_user(&ctx, "ADMIN").await;

    // El trabajador vincula un proceso de su área, que el jefe no puede ver.
    let ops = area(&ctx, "Operaciones").await;
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&ops)
        .bind(&worker.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let restricted = process(&ctx, "Proceso restringido", Some(&ops)).await;
    let v = create(
        &ctx,
        &worker,
        json!({"title": "Tarea del trabajador", "processId": restricted}),
    )
    .await;
    assert_eq!(v["processTitle"], "Proceso restringido");
    let id = v["id"].as_str().unwrap();
    let path = format!("/api/todos/{id}");
    let (_, seen_by_boss) = ctx.request("GET", &path, Some(&boss), None).await;
    assert!(
        seen_by_boss["processTitle"].is_null() && seen_by_boss["processId"].is_null(),
        "{seen_by_boss}"
    );

    for (who, expected) in [
        (&worker, 200),
        (&boss, 200),
        (&admin, 200),
        (&stranger, 404),
        (&foreign, 404),
    ] {
        let (s, _) = ctx.request("GET", &path, Some(who), None).await;
        assert_eq!(s, expected, "GET como {}", who.id);
        let (s, _) = ctx
            .request("GET", &format!("{path}/events"), Some(who), None)
            .await;
        assert_eq!(s, expected, "events como {}", who.id);
    }
    // Solo el dueño modifica.
    for (who, expected) in [
        (&boss, 403),
        (&admin, 403),
        (&stranger, 404),
        (&foreign, 404),
    ] {
        let (s, _) = ctx
            .request("PATCH", &path, Some(who), Some(json!({"title": "hack"})))
            .await;
        assert_eq!(s, expected, "PATCH como {}", who.id);
        let (s, _) = ctx
            .request("POST", &format!("{path}/start"), Some(who), None)
            .await;
        assert_eq!(s, expected, "start como {}", who.id);
        let (s, _) = ctx.request("DELETE", &path, Some(who), None).await;
        assert_eq!(s, expected, "DELETE como {}", who.id);
    }
    let (s, v) = ctx
        .request(
            "PATCH",
            &path,
            Some(&worker),
            Some(json!({"title": "Nuevo"})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["title"], "Nuevo");
}

#[tokio::test]
async fn patch_put_quick_and_delete() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("EDITOR", None).await;
    let (s, q) = ctx
        .request(
            "POST",
            "/api/todos/quick",
            Some(&u),
            Some(json!({"title": "Rápida", "dueAt": "2031-05-01T10:00:00Z"})),
        )
        .await;
    assert_eq!(s, 201, "{q}");
    let id = q["id"].as_str().unwrap();
    let path = format!("/api/todos/{id}");
    let t = tag(&ctx, &ctx.org_id, "a").await;

    let (s, v) = ctx
        .request(
            "PATCH",
            &path,
            Some(&u),
            Some(json!({"description": "algo", "tagIds": [t], "priority": 1})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["description"], "algo");
    assert_eq!(v["dueAt"], "2031-05-01T10:00:00Z");
    assert_eq!(v["tags"][0]["id"], t);
    let (_, v) = ctx
        .request(
            "PATCH",
            &path,
            Some(&u),
            Some(json!({"description": null, "dueAt": null})),
        )
        .await;
    assert!(v["description"].is_null());
    assert!(v["dueAt"].is_null());
    assert_eq!(v["priority"], 1);
    assert_eq!(v["tags"].as_array().unwrap().len(), 1, "tags sin cambios");

    let (s, v) = ctx
        .request("PUT", &path, Some(&u), Some(json!({"title": "Reemplazo"})))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["priority"], 0);
    assert_eq!(v["tags"].as_array().unwrap().len(), 0);
    assert_eq!(activity_count(&ctx, id, "updated").await, 3);

    let (s, _) = ctx.request("DELETE", &path, Some(&u), None).await;
    assert_eq!(s, 204);
    let (s, _) = ctx.request("GET", &path, Some(&u), None).await;
    assert_eq!(s, 404);
    assert_eq!(activity_count(&ctx, id, "deleted").await, 1);
}

#[tokio::test]
async fn transitions_with_reason() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("VIEWER", None).await;
    let v = create(&ctx, &u, json!({"title": "Flujo"})).await;
    let id = v["id"].as_str().unwrap();
    let t = |a: &str| format!("/api/todos/{id}/{a}");

    let (s, _) = ctx.request("POST", &t("pause"), Some(&u), None).await;
    assert_eq!(s, 409, "no se pausa lo que no empezó");
    let (s, v) = ctx
        .request(
            "POST",
            &t("start"),
            Some(&u),
            Some(json!({"reason": "arranco"})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["todo"]["status"], "IN_PROGRESS");
    let (_, v) = ctx
        .request(
            "POST",
            &t("pause"),
            Some(&u),
            Some(json!({"reason": "reunión"})),
        )
        .await;
    assert_eq!(v["todo"]["status"], "PENDING");
    let (_, v) = ctx.request("POST", &t("complete"), Some(&u), None).await;
    assert_eq!(v["todo"]["status"], "COMPLETED");
    assert!(v["todo"]["completedAt"].is_string());
    assert!(v["nextOccurrence"].is_null());
    let (s, _) = ctx.request("POST", &t("complete"), Some(&u), None).await;
    assert_eq!(s, 409);
    let (_, v) = ctx
        .request(
            "POST",
            &t("reopen"),
            Some(&u),
            Some(json!({"reason": "faltó algo"})),
        )
        .await;
    assert_eq!(v["todo"]["status"], "PENDING");
    assert!(v["todo"]["completedAt"].is_null());
    let (_, v) = ctx.request("POST", &t("cancel"), Some(&u), None).await;
    assert_eq!(v["todo"]["status"], "CANCELLED");
    let (s, _) = ctx.request("POST", &t("volar"), Some(&u), None).await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request(
            "POST",
            &t("start"),
            Some(&u),
            Some(json!({"reason": "r".repeat(1001)})),
        )
        .await;
    assert_eq!(s, 400);

    let (_, ev) = ctx
        .request("GET", &format!("/api/todos/{id}/events"), Some(&u), None)
        .await;
    let types: Vec<&str> = ev
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        [
            "CANCELLED",
            "REOPENED",
            "COMPLETED",
            "PAUSED",
            "STARTED",
            "CREATED"
        ]
    );
    assert_eq!(ev[1]["reason"], "faltó algo");
    for a in ["started", "paused", "completed", "reopened", "cancelled"] {
        assert_eq!(activity_count(&ctx, id, a).await, 1, "{a}");
    }
    let reason: Option<String> = sqlx::query_scalar(
        "SELECT reason FROM activity_log WHERE entity_id = $1 AND action = 'paused'",
    )
    .bind(id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(reason.as_deref(), Some("reunión"));
}

#[tokio::test]
async fn completing_recurring_creates_next_occurrence() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("VIEWER", None).await;
    let t = tag(&ctx, &ctx.org_id, "rutina").await;
    // Vence en el futuro: la siguiente es la ocurrencia posterior al vencimiento.
    let root = create(
        &ctx,
        &u,
        json!({
            "title": "Respaldo diario",
            "dueAt": "2030-03-01T09:00:00Z",
            "alarmAt": "2030-03-01T08:45:00Z",
            "rrule": "FREQ=DAILY;COUNT=3",
            "tagIds": [t],
        }),
    )
    .await;
    let root_id = root["id"].as_str().unwrap().to_string();
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/todos/{root_id}/complete"),
            Some(&u),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let next = &v["nextOccurrence"];
    assert_eq!(next["dueAt"], "2030-03-02T09:00:00Z");
    assert_eq!(next["alarmAt"], "2030-03-02T08:45:00Z", "misma antelación");
    assert_eq!(next["parentTodoId"], root_id);
    assert_eq!(next["status"], "PENDING");
    assert_eq!(next["rrule"], "FREQ=DAILY;COUNT=3");
    assert_eq!(next["tags"][0]["id"], t);
    let next_id = next["id"].as_str().unwrap().to_string();

    // Reabrir y volver a completar la raíz no duplica la ocurrencia.
    ctx.request(
        "POST",
        &format!("/api/todos/{root_id}/reopen"),
        Some(&u),
        None,
    )
    .await;
    let (_, v) = ctx
        .request(
            "POST",
            &format!("/api/todos/{root_id}/complete"),
            Some(&u),
            None,
        )
        .await;
    assert!(v["nextOccurrence"].is_null(), "{v}");

    // La siguiente se ancla a la raíz (DTSTART = vencimiento de la raíz).
    let (_, v) = ctx
        .request(
            "POST",
            &format!("/api/todos/{next_id}/complete"),
            Some(&u),
            None,
        )
        .await;
    let third = &v["nextOccurrence"];
    assert_eq!(third["dueAt"], "2030-03-03T09:00:00Z");
    assert_eq!(third["parentTodoId"], root_id);
    // COUNT=3: después de la tercera no hay más.
    let third_id = third["id"].as_str().unwrap().to_string();
    let (_, v) = ctx
        .request(
            "POST",
            &format!("/api/todos/{third_id}/complete"),
            Some(&u),
            None,
        )
        .await;
    assert!(v["nextOccurrence"].is_null());

    let created_by_recurrence: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE action = 'created' AND reason = 'recurrence'",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(created_by_recurrence, 2);

    // Borrar la raíz no borra la serie: la primera ocurrencia pasa a ser la raíz.
    let (s, _) = ctx
        .request("DELETE", &format!("/api/todos/{root_id}"), Some(&u), None)
        .await;
    assert_eq!(s, 204);
    let (s, v) = ctx
        .request("GET", &format!("/api/todos/{third_id}"), Some(&u), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["parentTodoId"], next_id);
}

#[tokio::test]
async fn overdue_recurring_skips_to_future() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("VIEWER", None).await;
    let root = create(
        &ctx,
        &u,
        json!({"title": "Semanal", "dueAt": "2020-01-06T10:00:00Z", "rrule": "FREQ=WEEKLY"}),
    )
    .await;
    let (_, v) = ctx
        .request(
            "POST",
            &format!("/api/todos/{}/complete", root["id"].as_str().unwrap()),
            Some(&u),
            None,
        )
        .await;
    let due: jiff::Timestamp = v["nextOccurrence"]["dueAt"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    assert!(due > jiff::Timestamp::now());
    assert!(due < jiff::Timestamp::now() + jiff::SignedDuration::from_hours(24 * 7 + 1));
    // Mismo día de la semana y hora que la serie (lunes 10:00 UTC).
    let dt = jiff::tz::Offset::UTC.to_datetime(due);
    assert_eq!(dt.weekday(), jiff::civil::Weekday::Monday);
    assert_eq!(dt.hour(), 10);
}

#[tokio::test]
async fn team_view_authorization() {
    let Some(ctx) = ctx().await else { return };
    let boss = ctx.user("VIEWER", None).await;
    let mid = ctx.user("VIEWER", None).await;
    let worker = ctx.user("VIEWER", None).await;
    let outsider = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let b = org_node(&ctx, &boss.id, None).await;
    let m = org_node(&ctx, &mid.id, Some(&b)).await;
    org_node(&ctx, &worker.id, Some(&m)).await;
    org_node(&ctx, &outsider.id, None).await;
    let (_, foreign) = other_org_user(&ctx, "ADMIN").await;
    create(&ctx, &mid, json!({"title": "De mid"})).await;
    create(&ctx, &worker, json!({"title": "De worker"})).await;
    create(&ctx, &boss, json!({"title": "Del jefe"})).await;
    create(&ctx, &outsider, json!({"title": "Ajena"})).await;

    let (s, v) = ctx
        .request("GET", "/api/todos/team", Some(&boss), None)
        .await;
    assert_eq!(s, 200, "{v}");
    let users: Vec<&str> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|g| g["userId"].as_str().unwrap())
        .collect();
    assert_eq!(users.len(), 2);
    assert!(users.contains(&mid.id.as_str()) && users.contains(&worker.id.as_str()));
    assert!(!v.to_string().contains("Ajena") && !v.to_string().contains("Del jefe"));

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/todos/team?rootUserId={}", mid.id),
            Some(&boss),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["todos"][0]["title"], "De worker");

    let (s, v) = ctx
        .request("GET", "/api/todos/team", Some(&mid), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v.as_array().unwrap().len(), 1);

    // Un subordinado no ve el equipo de su jefe, ni alguien de otra rama.
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/todos/team?rootUserId={}", boss.id),
            Some(&worker),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/todos/team?rootUserId={}", mid.id),
            Some(&outsider),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/todos/team?rootUserId={}", boss.id),
            Some(&foreign),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/todos/team?rootUserId={}", boss.id),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v.as_array().unwrap().len(), 2);
    let (s, v) = ctx
        .request("GET", "/api/todos/team", Some(&worker), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v, json!([]));
}

#[tokio::test]
async fn pagination_with_cursor() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("VIEWER", None).await;
    for (i, due) in ["2030-01-01T00:00:00Z", "2030-01-02T00:00:00Z"]
        .iter()
        .enumerate()
    {
        create(&ctx, &u, json!({"title": format!("t{i}"), "dueAt": due})).await;
    }
    create(&ctx, &u, json!({"title": "sin fecha 1"})).await;
    create(&ctx, &u, json!({"title": "sin fecha 2"})).await;
    let mut seen = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let uri = match &cursor {
            Some(c) => format!("/api/todos?limit=1&cursor={c}"),
            None => "/api/todos?limit=1".to_string(),
        };
        let (s, v) = ctx.request("GET", &uri, Some(&u), None).await;
        assert_eq!(s, 200, "{v}");
        for it in v["items"].as_array().unwrap() {
            seen.push(it["title"].as_str().unwrap().to_string());
        }
        match v["nextCursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => break,
        }
    }
    assert_eq!(seen.len(), 4, "{seen:?}");
    assert_eq!(&seen[..2], ["t0", "t1"]);
    let (s, _) = ctx
        .request("GET", "/api/todos?cursor=%%%", Some(&u), None)
        .await;
    assert_eq!(s, 400);
}

// ───────────────────────── Push ─────────────────────────

fn b64(b: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

fn subscriber(seed: u8) -> (p256::SecretKey, String, [u8; 16]) {
    let sk = p256::SecretKey::from_slice(&[seed; 32]).unwrap();
    let p = kimeku_server::domain::todos::webpush::point_bytes(&sk.public_key());
    (sk, b64(&p), [seed; 16])
}

#[tokio::test]
async fn push_subscriptions() {
    let Some(ctx) = ctx().await else { return };
    let a = ctx.user("VIEWER", None).await;
    let b = ctx.user("VIEWER", None).await;
    let client = ctx.client("C").await;
    let cu = ctx.user("CLIENT", Some(&client)).await;
    let (_, p256dh, auth) = subscriber(5);
    let endpoint = "https://fcm.googleapis.com/fcm/send/abc123";
    let body = json!({"endpoint": endpoint, "keys": {"p256dh": p256dh, "auth": b64(&auth)}, "expirationTime": null});

    let (s, v) = ctx
        .request("GET", "/api/push/vapid-public-key", Some(&a), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["enabled"], false);
    let (s, _) = ctx
        .request("GET", "/api/push/vapid-public-key", None, None)
        .await;
    assert_eq!(s, 401);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/push/subscriptions",
            Some(&cu),
            Some(body.clone()),
        )
        .await;
    assert_eq!(s, 403);

    for bad in [
        json!({"endpoint": "http://fcm.googleapis.com/x", "keys": {"p256dh": p256dh, "auth": b64(&auth)}}),
        json!({"endpoint": "https://169.254.169.254/latest", "keys": {"p256dh": p256dh, "auth": b64(&auth)}}),
        json!({"endpoint": "https://intranet.local/push", "keys": {"p256dh": p256dh, "auth": b64(&auth)}}),
        json!({"endpoint": endpoint, "keys": {"p256dh": "AAAA", "auth": b64(&auth)}}),
        json!({"endpoint": endpoint, "keys": {"p256dh": p256dh, "auth": "corto"}}),
        json!({"endpoint": format!("{endpoint}{}", "a".repeat(3000)), "keys": {"p256dh": p256dh, "auth": b64(&auth)}}),
    ] {
        let (s, v) = ctx
            .request(
                "POST",
                "/api/push/subscriptions",
                Some(&a),
                Some(bad.clone()),
            )
            .await;
        assert_eq!(s, 400, "{bad} -> {v}");
    }

    let (s, v) = ctx
        .request(
            "POST",
            "/api/push/subscriptions",
            Some(&a),
            Some(body.clone()),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let (s, _) = ctx
        .request(
            "POST",
            "/api/push/subscriptions",
            Some(&a),
            Some(body.clone()),
        )
        .await;
    assert_eq!(s, 201, "renovar");
    let owner = |ctx: &TestCtx| {
        let pool = ctx.state.pool.clone();
        async move {
            sqlx::query_scalar::<_, String>(
                "SELECT user_id FROM push_subscriptions WHERE endpoint = $1",
            )
            .bind(endpoint)
            .fetch_all(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(owner(&ctx).await, vec![a.id.clone()]);

    // B no puede borrar la de A.
    let (s, _) = ctx
        .request(
            "DELETE",
            "/api/push/subscriptions",
            Some(&b),
            Some(json!({"endpoint": endpoint})),
        )
        .await;
    assert_eq!(s, 204);
    assert_eq!(owner(&ctx).await, vec![a.id.clone()]);

    // El mismo navegador se suscribe con otra cuenta: pasa a B (se borra la de A).
    ctx.request(
        "POST",
        "/api/push/subscriptions",
        Some(&b),
        Some(body.clone()),
    )
    .await;
    assert_eq!(owner(&ctx).await, vec![b.id.clone()]);

    let (s, _) = ctx
        .request(
            "DELETE",
            "/api/push/subscriptions",
            Some(&b),
            Some(json!({"endpoint": endpoint})),
        )
        .await;
    assert_eq!(s, 204);
    assert!(owner(&ctx).await.is_empty());
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'push_subscription'",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 3, "creada A, creada B, borrada B");
}

type Request = (String, axum::http::HeaderMap, Vec<u8>);

#[derive(Clone, Default)]
struct Captured(Arc<Mutex<Vec<Request>>>);

async fn push_server() -> (String, Captured) {
    use axum::extract::{Path, State};
    let cap = Captured::default();
    let app = axum::Router::new()
        .route(
            "/push/{kind}",
            axum::routing::post(
                |State(cap): State<Captured>,
                 Path(kind): Path<String>,
                 headers: axum::http::HeaderMap,
                 body: axum::body::Bytes| async move {
                    cap.0
                        .lock()
                        .unwrap()
                        .push((kind.clone(), headers, body.to_vec()));
                    use axum::response::IntoResponse;
                    match kind.as_str() {
                        "gone" => StatusCode::GONE.into_response(),
                        // Un servicio que redirige: el aviso no debe seguir la redirección.
                        "redirect" => (
                            StatusCode::TEMPORARY_REDIRECT,
                            [(axum::http::header::LOCATION, "/push/followed")],
                        )
                            .into_response(),
                        _ => StatusCode::CREATED.into_response(),
                    }
                },
            ),
        )
        .with_state(cap.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), cap)
}

#[tokio::test]
async fn alarms_send_encrypted_push_and_prune() {
    let Some(ctx) = ctx().await else { return };
    use kimeku_server::jobs::alarms;

    // Sin VAPID: no hace nada ni marca nada.
    let u = ctx.user("VIEWER", None).await;
    let v = create(
        &ctx,
        &u,
        json!({"title": "Pagar factura", "description": "Factura 123 del proveedor", "alarmAt": "2020-01-01T00:00:00Z"}),
    )
    .await;
    let todo_id = v["id"].as_str().unwrap().to_string();
    let rec = create(
        &ctx,
        &u,
        json!({"title": "Diaria", "dueAt": "2020-01-01T09:00:00Z", "alarmAt": "2020-01-01T08:50:00Z", "rrule": "FREQ=DAILY"}),
    )
    .await;
    let rec_id = rec["id"].as_str().unwrap().to_string();
    let stats = alarms::run_once(&ctx.state).await.unwrap();
    assert_eq!(stats, alarms::AlarmStats::default());

    // Con VAPID
    let vapid_private = b64(&[42u8; 32]);
    let mut config = (*ctx.state.config).clone();
    config.vapid_private_key = Some(vapid_private.clone());
    config.vapid_subject = Some("mailto:ops@example.com".into());
    let state = kimeku_server::AppState::new(ctx.state.pool.clone(), config).unwrap();
    let vapid =
        kimeku_server::domain::todos::webpush::VapidKeys::from_config(&vapid_private, None, None)
            .unwrap();

    let (base, cap) = push_server().await;
    let (sk, p256dh, auth) = subscriber(9);
    for kind in ["ok", "gone"] {
        sqlx::query("INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth) VALUES ($1, $2, $3, $4)")
            .bind(&u.id)
            .bind(format!("{base}/push/{kind}"))
            .bind(&p256dh)
            .bind(b64(&auth))
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    // La tarea normal no envía a hosts fuera de la lista (y descarta esas suscripciones).
    // Aquí se usa la variante de test que permite el servidor local.
    let stats = alarms::run_once_any_endpoint(&state).await.unwrap();
    assert_eq!(stats.scanned, 2, "{stats:?}");
    assert_eq!(stats.sent, 2);
    assert_eq!(stats.pruned, 2);

    let reqs = cap.0.lock().unwrap().clone();
    assert_eq!(reqs.len(), 4);
    let mut payloads = Vec::new();
    for (kind, headers, body) in &reqs {
        assert_eq!(headers["content-encoding"], "aes128gcm");
        assert!(headers.contains_key("ttl"));
        let authz = headers["authorization"].to_str().unwrap();
        // VAPID: firma ES256 verificable con la clave pública anunciada.
        let (t, k) = authz
            .strip_prefix("vapid t=")
            .unwrap()
            .split_once(", k=")
            .unwrap();
        assert_eq!(k, vapid.public_key_b64());
        let (signing_input, sig) = t.rsplit_once('.').unwrap();
        use base64::Engine;
        use p256::ecdsa::signature::Verifier;
        let sig = p256::ecdsa::Signature::from_slice(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(sig)
                .unwrap(),
        )
        .unwrap();
        let vk = p256::ecdsa::VerifyingKey::from_sec1_bytes(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(k)
                .unwrap(),
        )
        .unwrap();
        vk.verify(signing_input.as_bytes(), &sig).unwrap();
        let claims: Value = serde_json::from_slice(
            &base64::engine::general_purpose::URL_SAFE_NO_PAD
                .decode(signing_input.split_once('.').unwrap().1)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(claims["aud"], base);
        assert_eq!(claims["sub"], "mailto:ops@example.com");
        let _ = kind;
        let plain = kimeku_server::domain::todos::webpush::decrypt(body, &sk, &auth).unwrap();
        payloads.push(serde_json::from_slice::<Value>(&plain).unwrap());
    }
    let p = payloads
        .iter()
        .find(|p| p["todoId"] == todo_id.as_str())
        .unwrap();
    assert_eq!(p["title"], "Pagar factura");
    assert_eq!(p["body"], "Factura 123 del proveedor");
    assert_eq!(p.as_object().unwrap().len(), 3, "solo title, body y todoId");

    let sent: bool =
        sqlx::query_scalar("SELECT alarm_sent_at IS NOT NULL FROM todos WHERE id = $1")
            .bind(&todo_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert!(sent);
    // Recurrente: la alarma pasa a la próxima ocurrencia futura (10 min antes de las 09:00).
    let (alarm, sent_at): (String, Option<String>) = sqlx::query_as(
        "SELECT to_char(alarm_at AT TIME ZONE 'UTC', 'HH24:MI'), alarm_sent_at::text FROM todos WHERE id = $1",
    )
    .bind(&rec_id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(alarm, "08:50");
    assert!(sent_at.is_none());
    let future: bool = sqlx::query_scalar("SELECT alarm_at > now() FROM todos WHERE id = $1")
        .bind(&rec_id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert!(future);
    let subs: i64 = sqlx::query_scalar("SELECT count(*) FROM push_subscriptions")
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(subs, 1, "la que respondió 410 se borró");
    assert_eq!(activity_count(&ctx, &todo_id, "alarm_sent").await, 1);

    // Nada pendiente: segunda pasada vacía. La tarea normal descarta endpoints no permitidos.
    let stats = alarms::run_once(&state).await.unwrap();
    assert_eq!(stats.scanned, 0);
    sqlx::query("UPDATE todos SET alarm_at = now() - interval '1 minute', alarm_sent_at = NULL WHERE id = $1")
        .bind(&todo_id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let stats = alarms::run_once(&state).await.unwrap();
    assert_eq!((stats.scanned, stats.sent, stats.pruned), (1, 0, 1));
    assert_eq!(
        cap.0.lock().unwrap().len(),
        4,
        "no se contactó el host no permitido"
    );

    let (s, v) = kimeku_server_request_vapid(&state, &u).await;
    assert_eq!(s, 200);
    assert_eq!(v["enabled"], true);
    assert_eq!(v["publicKey"], vapid.public_key_b64());
}

async fn kimeku_server_request_vapid(
    state: &kimeku_server::AppState,
    u: &TestUser,
) -> (StatusCode, Value) {
    use tower::ServiceExt;
    let app = kimeku_server::app(state.clone());
    let req = axum::http::Request::builder()
        .uri("/api/push/vapid-public-key")
        .header("cookie", &u.cookie)
        .body(axum::body::Body::empty())
        .unwrap();
    let resp = app.oneshot(req).await.unwrap();
    let s = resp.status();
    let b = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (s, serde_json::from_slice(&b).unwrap())
}

const EVIL_RULE: &str = "FREQ=HOURLY;BYMINUTE=0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59;BYSECOND=0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15,16,17,18,19,20,21,22,23,24,25,26,27,28,29,30,31,32,33,34,35,36,37,38,39,40,41,42,43,44,45,46,47,48,49,50,51,52,53,54,55,56,57,58,59";

#[tokio::test]
async fn recurrence_dos_rules_and_out_of_range_dates_are_rejected() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("EDITOR", None).await;
    for body in [
        json!({"title": "x", "dueAt": "2026-01-01T00:00:00Z", "rrule": EVIL_RULE}),
        json!({"title": "x", "rrule": "FREQ=HOURLY;BYMINUTE=0"}),
        json!({"title": "x", "rrule": "FREQ=DAILY;BYSECOND=1"}),
        json!({"title": "x", "rrule": "FREQ=MONTHLY;BYDAY=MO;BYSETPOS=1"}),
        json!({"title": "x", "rrule": "FREQ=SECONDLY"}),
        json!({"title": "x", "rrule": "DTSTART:00010101T000000Z\nRRULE:FREQ=HOURLY"}),
        json!({"title": "x", "dueAt": "0001-01-01T00:00:00Z", "rrule": "FREQ=HOURLY"}),
        json!({"title": "x", "dueAt": "1969-12-31T23:59:59Z"}),
        json!({"title": "x", "alarmAt": "2101-01-01T00:00:00Z"}),
        json!({"title": "x", "rrule": "FREQ=DAILY", "rruleUntil": "9999-01-01T00:00:00Z"}),
    ] {
        let (s, v) = ctx
            .request("POST", "/api/todos", Some(&u), Some(body.clone()))
            .await;
        assert_eq!(s, 400, "{body} -> {v}");
    }
    let (s, _) = ctx
        .request(
            "POST",
            "/api/todos/quick",
            Some(&u),
            Some(json!({"title": "x", "dueAt": "0001-01-01T00:00:00Z"})),
        )
        .await;
    assert_eq!(s, 400);
    let v = create(
        &ctx,
        &u,
        json!({"title": "Diaria", "dueAt": "1970-01-01T09:00:00Z", "rrule": "FREQ=DAILY"}),
    )
    .await;
    let id = v["id"].as_str().unwrap().to_string();
    for patch in [
        json!({"rrule": EVIL_RULE}),
        json!({"dueAt": "0001-01-01T00:00:00Z"}),
    ] {
        let (s, v) = ctx
            .request(
                "PATCH",
                &format!("/api/todos/{id}"),
                Some(&u),
                Some(patch.clone()),
            )
            .await;
        assert_eq!(s, 400, "{patch} -> {v}");
    }

    // Una serie diaria válida desde 1970 se completa rápido y salta al futuro.
    let t = std::time::Instant::now();
    let (s, v) = ctx
        .request("POST", &format!("/api/todos/{id}/complete"), Some(&u), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert!(
        t.elapsed() < std::time::Duration::from_secs(3),
        "{:?}",
        t.elapsed()
    );
    let next = v["nextOccurrence"]["dueAt"].as_str().unwrap();
    assert!(next > jiff::Timestamp::now().to_string().as_str(), "{next}");
    assert!(
        next.ends_with("09:00:00Z") || next.contains("T09:00:00"),
        "{next}"
    );

    // Una regla maliciosa guardada antes del arreglo no bloquea: no hay siguiente ocurrencia.
    let preexisting = create(&ctx, &u, json!({"title": "Antigua"})).await;
    let preexisting = preexisting["id"].as_str().unwrap().to_string();
    sqlx::query(
        "UPDATE todos SET rrule = $2, due_at = '0001-01-01T00:00:00Z', alarm_at = '0001-01-01T00:00:00Z' WHERE id = $1",
    )
    .bind(&preexisting)
    .bind(EVIL_RULE)
    .execute(&ctx.state.pool)
    .await
    .unwrap();
    let t = std::time::Instant::now();
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/todos/{preexisting}/complete"),
            Some(&u),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["nextOccurrence"], Value::Null);
    assert!(
        t.elapsed() < std::time::Duration::from_secs(3),
        "{:?}",
        t.elapsed()
    );
}

#[tokio::test]
async fn unauthorized_requests_do_not_wait_for_row_locks() {
    let Some(ctx) = ctx().await else { return };
    let owner = ctx.user("EDITOR", None).await;
    let stranger = ctx.user("EDITOR", None).await;
    let v = create(&ctx, &owner, json!({"title": "Bloqueada"})).await;
    let id = v["id"].as_str().unwrap().to_string();
    // Otra transacción mantiene bloqueada la fila.
    let mut hold = ctx.state.pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM todos WHERE id = $1 FOR UPDATE")
        .bind(&id)
        .execute(&mut *hold)
        .await
        .unwrap();
    let wait = std::time::Duration::from_secs(3);
    for (method, path, body) in [
        (
            "PATCH",
            format!("/api/todos/{id}"),
            Some(json!({"title": "x"})),
        ),
        ("DELETE", format!("/api/todos/{id}"), None),
        ("POST", format!("/api/todos/{id}/complete"), None),
    ] {
        let r = tokio::time::timeout(wait, ctx.request(method, &path, Some(&stranger), body))
            .await
            .expect("no debe esperar al bloqueo");
        assert_eq!(r.0, 404, "{method} {path}");
    }
    hold.rollback().await.unwrap();
}

#[tokio::test]
async fn alarms_skip_disabled_and_client_owners_and_never_follow_redirects() {
    let Some(ctx) = ctx().await else { return };
    use kimeku_server::jobs::alarms;
    let vapid_private = b64(&[42u8; 32]);
    let mut config = (*ctx.state.config).clone();
    config.vapid_private_key = Some(vapid_private);
    config.vapid_subject = Some("mailto:ops@example.com".into());
    let state = kimeku_server::AppState::new(ctx.state.pool.clone(), config).unwrap();
    let (base, cap) = push_server().await;
    let (_, p256dh, auth) = subscriber(3);

    let active = ctx.user("VIEWER", None).await;
    let disabled = ctx.user("VIEWER", None).await;
    let client = ctx.client("C").await;
    let client_user = ctx.user("CLIENT", Some(&client)).await;
    let mut todo_of = std::collections::HashMap::new();
    for (u, kind) in [
        (&active, "redirect"),
        (&disabled, "ok"),
        (&client_user, "ok"),
    ] {
        let id: String = sqlx::query_scalar(
            "INSERT INTO todos (org_id, owner_id, title, alarm_at) VALUES ($1, $2, 'Aviso', now() - interval '1 minute') RETURNING id",
        )
        .bind(&ctx.org_id)
        .bind(&u.id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
        todo_of.insert(u.id.clone(), id);
        sqlx::query("INSERT INTO push_subscriptions (user_id, endpoint, p256dh, auth) VALUES ($1, $2, $3, $4)")
            .bind(&u.id)
            .bind(format!("{base}/push/{kind}?u={}", u.id))
            .bind(&p256dh)
            .bind(b64(&auth))
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(&disabled.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();

    let stats = alarms::run_once_any_endpoint(&state).await.unwrap();
    assert_eq!(
        stats.scanned, 1,
        "solo el usuario activo e interno: {stats:?}"
    );
    assert_eq!(
        (stats.sent, stats.failed),
        (0, 1),
        "la redirección no se sigue"
    );
    let kinds: Vec<String> = cap.0.lock().unwrap().iter().map(|r| r.0.clone()).collect();
    assert_eq!(kinds, vec!["redirect".to_string()], "nunca /push/followed");
    for (u, expect_sent) in [(&active, true), (&disabled, false), (&client_user, false)] {
        let sent: bool =
            sqlx::query_scalar("SELECT alarm_sent_at IS NOT NULL FROM todos WHERE id = $1")
                .bind(&todo_of[&u.id])
                .fetch_one(&ctx.state.pool)
                .await
                .unwrap();
        assert_eq!(sent, expect_sent, "{}", u.id);
    }
}

#[tokio::test]
async fn push_endpoint_of_another_org_cannot_be_taken_over() {
    let Some(ctx) = ctx().await else { return };
    let a = ctx.user("VIEWER", None).await;
    let (_, foreign) = other_org_user(&ctx, "VIEWER").await;
    let (_, p256dh, auth) = subscriber(7);
    let endpoint = "https://fcm.googleapis.com/fcm/send/shared-browser";
    let body = json!({"endpoint": endpoint, "keys": {"p256dh": p256dh, "auth": b64(&auth)}});
    let (s, v) = ctx
        .request(
            "POST",
            "/api/push/subscriptions",
            Some(&foreign),
            Some(body.clone()),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let (s, v) = ctx
        .request(
            "POST",
            "/api/push/subscriptions",
            Some(&a),
            Some(body.clone()),
        )
        .await;
    assert_eq!(s, 409, "{v}");
    assert!(!v.to_string().contains(&foreign.id), "{v}");
    let owners: Vec<String> =
        sqlx::query_scalar("SELECT user_id FROM push_subscriptions WHERE endpoint = $1")
            .bind(endpoint)
            .fetch_all(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(
        owners,
        vec![foreign.id.clone()],
        "la suscripción ajena sigue intacta"
    );
}
