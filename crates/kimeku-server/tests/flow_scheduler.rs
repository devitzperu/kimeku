//! Flows: disparadores cron (validación, programación, planificador) y lista global de
//! ejecuciones. Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).
#![cfg(feature = "test-support")]

use axum::http::StatusCode;
use jiff::Timestamp;
use kimeku_server::jobs::flow_scheduler;
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

async fn process(ctx: &TestCtx, org_id: &str, created_by: Option<&str>) -> String {
    sqlx::query_scalar(
        "INSERT INTO processes (org_id, title, created_by) VALUES ($1, 'Proceso cron', $2) RETURNING id",
    )
    .bind(org_id)
    .bind(created_by)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap()
}

fn graph() -> (Value, Value) {
    (
        json!([
            {"id": "start", "type": "start", "position": {"x": 0, "y": 0}, "data": {}},
            {"id": "end", "type": "end", "position": {"x": 0, "y": 0}, "data": {}}
        ]),
        json!([{"id": "e1", "source": "start", "target": "end"}]),
    )
}

fn cron(expression: &str, timezone: &str) -> Value {
    json!({"type": "cron", "config": {"expression": expression, "timezone": timezone}})
}

async fn create(ctx: &TestCtx, u: &TestUser, pid: &str, triggers: Value) -> (StatusCode, Value) {
    let (nodes, edges) = graph();
    ctx.request(
        "POST",
        "/api/flows",
        Some(u),
        Some(json!({"processId": pid, "name": "Cron", "nodes": nodes, "edges": edges, "triggers": triggers})),
    )
    .await
}

async fn create_ok(ctx: &TestCtx, u: &TestUser, pid: &str, triggers: Value) -> String {
    let (s, v) = create(ctx, u, pid, triggers).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_string()
}

/// Fuerza `next_run_at` de todos los disparadores del flow.
async fn set_next_run(ctx: &TestCtx, flow_id: &str, at: &str) {
    sqlx::query("UPDATE flow_cron_triggers SET next_run_at = $2::timestamptz WHERE flow_id = $1")
        .bind(flow_id)
        .bind(at)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
}

async fn next_run(ctx: &TestCtx, flow_id: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT to_char(next_run_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')
           FROM flow_cron_triggers WHERE flow_id = $1",
    )
    .bind(flow_id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap()
}

/// (triggered_by, scheduled_for, flow_version) de las ejecuciones del flow.
async fn executions(ctx: &TestCtx, flow_id: &str) -> Vec<(String, Option<String>, i32)> {
    sqlx::query_as(
        "SELECT triggered_by,
                to_char(scheduled_for AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'),
                flow_version
           FROM flow_executions WHERE flow_id = $1 ORDER BY scheduled_for, id",
    )
    .bind(flow_id)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap()
}

fn t(s: &str) -> Timestamp {
    s.parse().unwrap()
}

#[tokio::test]
async fn cron_triggers_are_validated_on_save() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let pid = process(&ctx, &ctx.org_id, None).await;

    for (bad, why) in [
        (json!([cron("no es cron", "UTC")]), "expresión inválida"),
        (json!([cron("61 * * * *", "UTC")]), "minuto fuera de rango"),
        (json!([cron("0 0 30 2 *", "UTC")]), "nunca ocurre"),
        (json!([cron("*/10 * * * * *", "UTC")]), "con segundos"),
        (
            json!([cron("0 9 * * *", "Marte/Olympus")]),
            "zona desconocida",
        ),
        (
            json!([{"type": "cron", "config": {"cron": "0 9 * * *"}}]),
            "campo antiguo",
        ),
        (
            json!([{"type": "cron", "config": {"expression": "0 9 * * *", "extra": 1}}]),
            "campo desconocido",
        ),
        (json!([{"type": "cron"}]), "sin config"),
        (
            json!([{"type": "manual", "config": {}}]),
            "manual con config",
        ),
        (json!([{"type": "schedule"}]), "tipo desconocido"),
        (
            json!([cron("0 9 * * *", "UTC"), cron(" 0  9 * * * ", "UTC")]),
            "repetido",
        ),
    ] {
        let (s, v) = create(&ctx, &editor, &pid, bad).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{why}: {v}");
    }
    let (s, v) = create(&ctx, &editor, &pid, json!([cron("*/10 * * * * *", "UTC")])).await;
    assert_eq!(s, 400);
    assert!(
        v.to_string().contains("intervalo mínimo"),
        "mensaje de frecuencia: {v}"
    );
    // Más de 10 disparadores.
    let many: Vec<Value> = (0..11)
        .map(|i| cron(&format!("{i} * * * *"), "UTC"))
        .collect();
    let (s, _) = create(&ctx, &editor, &pid, json!(many)).await;
    assert_eq!(s, 400);

    // Válido: forma canónica (espacios normalizados y zona por defecto UTC) y programado.
    let (s, v) = create(
        &ctx,
        &editor,
        &pid,
        json!([
            {"type": "manual"},
            {"type": "cron", "config": {"expression": " 0  9 * * 1-5 "}},
            cron("30 8 * * *", "America/Lima"),
        ]),
    )
    .await;
    assert_eq!(s, 201, "{v}");
    assert_eq!(
        v["triggers"][1],
        json!({"type": "cron", "config": {"expression": "0 9 * * 1-5", "timezone": "UTC"}})
    );
    let schedules = v["cronSchedules"].as_array().unwrap();
    assert_eq!(schedules.len(), 2);
    assert!(schedules.iter().all(|s| s["nextRunAt"].is_string()), "{v}");

    // Vista previa: 3 próximas ejecuciones; errores 400; anónimo 401; CLIENT 403.
    let (s, v) = ctx
        .request(
            "POST",
            "/api/flows/cron-preview",
            Some(&editor),
            Some(json!({"expression": "0 9 * * *", "timezone": "America/Lima"})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let runs = v["nextRuns"].as_array().unwrap();
    assert_eq!(runs.len(), 3);
    assert!(runs[0].as_str().unwrap().ends_with("T14:00:00Z"), "{v}");
    let (s, _) = ctx
        .request(
            "POST",
            "/api/flows/cron-preview",
            Some(&editor),
            Some(json!({"expression": "* * * * * *"})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/flows/cron-preview",
            None,
            Some(json!({"expression": "0 9 * * *"})),
        )
        .await;
    assert_eq!(s, 401);
    let client_id = ctx.client("ACME").await;
    let client = ctx.user("CLIENT", Some(&client_id)).await;
    let (s, _) = ctx
        .request(
            "POST",
            "/api/flows/cron-preview",
            Some(&client),
            Some(json!({"expression": "0 9 * * *"})),
        )
        .await;
    assert_eq!(s, 403);
}

#[tokio::test]
async fn scheduler_enqueues_once_per_slot_even_when_concurrent() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let pid = process(&ctx, &ctx.org_id, None).await;
    let id = create_ok(&ctx, &editor, &pid, json!([cron("*/5 * * * *", "UTC")])).await;
    let now = t("2026-06-01T12:01:00Z");
    set_next_run(&ctx, &id, "2026-06-01T12:00:00Z").await;

    // Dos planificadores a la vez (sin y con lock asesor): una sola ejecución.
    let pool = ctx.state.pool.clone();
    let (a, b, c) = tokio::join!(
        flow_scheduler::run_once(&pool, now),
        flow_scheduler::run_once(&pool, now),
        flow_scheduler::run_locked(&pool, now),
    );
    let enqueued = a.unwrap().enqueued + b.unwrap().enqueued + c.unwrap().map_or(0, |s| s.enqueued);
    assert_eq!(enqueued, 1);
    let ex = executions(&ctx, &id).await;
    assert_eq!(
        ex,
        vec![(
            "cron".to_string(),
            Some("2026-06-01T12:00:00Z".to_string()),
            1
        )]
    );
    assert_eq!(
        next_run(&ctx, &id).await.as_deref(),
        Some("2026-06-01T12:05:00Z")
    );

    // Otra pasada en el mismo instante no hace nada; si se vuelve a poner la misma ocurrencia
    // (p. ej. un reinicio), el índice único impide duplicarla.
    let st = flow_scheduler::run_once(&pool, now).await.unwrap();
    assert_eq!(st.enqueued, 0);
    set_next_run(&ctx, &id, "2026-06-01T12:00:00Z").await;
    let st = flow_scheduler::run_once(&pool, now).await.unwrap();
    assert_eq!(st.enqueued, 0);
    assert_eq!(executions(&ctx, &id).await.len(), 1);

    // Siguiente ocurrencia.
    let st = flow_scheduler::run_once(&pool, t("2026-06-01T12:05:10Z"))
        .await
        .unwrap();
    assert_eq!(st.enqueued, 1);
    assert_eq!(executions(&ctx, &id).await.len(), 2);

    // Entrada de la ejecución y trazabilidad: solo `created` del sistema en la ejecución.
    let (input, exec_id): (Value, String) = sqlx::query_as(
        "SELECT input, id FROM flow_executions WHERE flow_id = $1 ORDER BY scheduled_for LIMIT 1",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(input["scheduledFor"], "2026-06-01T12:00:00Z");
    assert_eq!(input["cron"]["expression"], "*/5 * * * *");
    let flow_noise: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_id = $1 AND action <> 'created'",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(flow_noise, 0, "el cron no registra nada en el flow");
    let acts: Vec<(String, String, String, Value)> = sqlx::query_as(
        "SELECT entity_type, action, actor_kind, after FROM activity_log WHERE entity_id = $1",
    )
    .bind(&exec_id)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(acts.len(), 1, "{acts:?}");
    assert_eq!(
        (acts[0].0.as_str(), acts[0].1.as_str(), acts[0].2.as_str()),
        ("flow_execution", "created", "system")
    );
    assert_eq!(acts[0].3["trigger"], "cron");
    assert_eq!(acts[0].3["flowId"], json!(id));
}

#[tokio::test]
async fn scheduler_catch_up_rule() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let pid = process(&ctx, &ctx.org_id, None).await;
    let pool = ctx.state.pool.clone();

    // Cada hora, 3 h sin planificador: se recupera una sola ocurrencia (la más reciente).
    let hourly = create_ok(&ctx, &editor, &pid, json!([cron("0 * * * *", "UTC")])).await;
    set_next_run(&ctx, &hourly, "2026-06-01T09:00:00Z").await;
    let st = flow_scheduler::run_once(&pool, t("2026-06-01T12:30:00Z"))
        .await
        .unwrap();
    assert_eq!(st.enqueued, 1);
    assert_eq!(
        executions(&ctx, &hourly).await,
        vec![(
            "cron".to_string(),
            Some("2026-06-01T12:00:00Z".to_string()),
            1
        )]
    );
    assert_eq!(
        next_run(&ctx, &hourly).await.as_deref(),
        Some("2026-06-01T13:00:00Z")
    );

    // Diaria a las 00:00 y ahora son las 12:30: la ocurrencia perdida tiene más de 1 h y se salta.
    let daily = create_ok(&ctx, &editor, &pid, json!([cron("0 0 * * *", "UTC")])).await;
    set_next_run(&ctx, &daily, "2026-05-30T00:00:00Z").await;
    let st = flow_scheduler::run_once(&pool, t("2026-06-01T12:30:00Z"))
        .await
        .unwrap();
    assert_eq!(st.enqueued, 0);
    assert_eq!(st.skipped, 1);
    assert!(executions(&ctx, &daily).await.is_empty());
    assert_eq!(
        next_run(&ctx, &daily).await.as_deref(),
        Some("2026-06-02T00:00:00Z")
    );
}

#[tokio::test]
async fn deactivate_stops_scheduling_and_edits_reschedule() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let pid = process(&ctx, &ctx.org_id, None).await;
    let pool = ctx.state.pool.clone();
    let id = create_ok(&ctx, &editor, &pid, json!([cron("* * * * *", "UTC")])).await;
    assert!(next_run(&ctx, &id).await.is_some());

    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/deactivate"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert!(next_run(&ctx, &id).await.is_none());
    assert!(v["cronSchedules"][0]["nextRunAt"].is_null(), "{v}");
    // Aunque la fila quedara vencida, un flow inactivo no se programa.
    set_next_run(&ctx, &id, "2026-06-01T12:00:00Z").await;
    let st = flow_scheduler::run_once(&pool, t("2026-06-01T12:00:30Z"))
        .await
        .unwrap();
    assert_eq!(st.enqueued, 0);
    assert!(executions(&ctx, &id).await.is_empty());
    sqlx::query("UPDATE flow_cron_triggers SET next_run_at = NULL WHERE flow_id = $1")
        .bind(&id)
        .execute(&pool)
        .await
        .unwrap();

    // Activar recalcula la próxima ejecución.
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/activate"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let next: Timestamp = next_run(&ctx, &id).await.unwrap().parse().unwrap();
    assert!(next > Timestamp::now());

    // Cambiar la expresión reemplaza el disparador; quitarlo lo borra.
    let (nodes, edges) = graph();
    let (s, v) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{id}"),
            Some(&editor),
            Some(json!({"name": "Cron", "nodes": nodes, "edges": edges,
                        "triggers": [cron("0 9 * * *", "Europe/Madrid")]})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let rows: Vec<(String, String)> =
        sqlx::query_as("SELECT expression, timezone FROM flow_cron_triggers WHERE flow_id = $1")
            .bind(&id)
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, vec![("0 9 * * *".into(), "Europe/Madrid".into())]);
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{id}"),
            Some(&editor),
            Some(json!({"name": "Cron", "nodes": nodes, "edges": edges, "triggers": [{"type": "manual"}]})),
        )
        .await;
    assert_eq!(s, 200);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM flow_cron_triggers WHERE flow_id = $1")
        .bind(&id)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn scheduler_uses_current_version() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let pid = process(&ctx, &ctx.org_id, None).await;
    let id = create_ok(&ctx, &editor, &pid, json!([cron("*/5 * * * *", "UTC")])).await;
    let (nodes, edges) = graph();
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{id}"),
            Some(&editor),
            Some(json!({"name": "Cron v2", "nodes": nodes, "edges": edges,
                        "triggers": [cron("*/5 * * * *", "UTC")]})),
        )
        .await;
    assert_eq!(s, 200);
    set_next_run(&ctx, &id, "2026-06-01T12:00:00Z").await;
    flow_scheduler::run_once(&ctx.state.pool, t("2026-06-01T12:00:05Z"))
        .await
        .unwrap();
    let ex = executions(&ctx, &id).await;
    assert_eq!(ex.len(), 1);
    assert_eq!(ex[0].2, 2);
    let snap: i64 =
        sqlx::query_scalar("SELECT count(*) FROM flow_versions WHERE flow_id = $1 AND version = 2")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(snap, 1);
}

// ───────────────────────── lista global de ejecuciones ─────────────────────────

async fn run(ctx: &TestCtx, u: &TestUser, flow_id: &str) -> String {
    let (s, v) = ctx
        .request("POST", &format!("/api/flows/{flow_id}/run"), Some(u), None)
        .await;
    assert_eq!(s, 202, "{v}");
    v["executionId"].as_str().unwrap().to_string()
}

fn ids(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn global_executions_list_is_authorized() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    kimeku_server::routes::flows::reset_run_rate_limit();
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let client_id = ctx.client("ACME").await;
    let client = ctx.user("CLIENT", Some(&client_id)).await;

    let open_pid = process(&ctx, &ctx.org_id, None).await;
    let restricted_pid = process(&ctx, &ctx.org_id, Some(&admin.id)).await;
    let open_flow = create_ok(&ctx, &admin, &open_pid, json!([])).await;
    let restricted_flow = create_ok(&ctx, &admin, &restricted_pid, json!([])).await;
    let area: String =
        sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Finanzas') RETURNING id")
            .bind(&ctx.org_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO process_areas (process_id, area_id) VALUES ($1, $2)")
        .bind(&restricted_pid)
        .bind(&area)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let e_open = run(&ctx, &admin, &open_flow).await;
    let e_restricted = run(&ctx, &admin, &restricted_flow).await;

    // Otra organización con su propia ejecución.
    let other_org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', 'otra') RETURNING id",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let other_pid = process(&ctx, &other_org, None).await;
    let other_flow: String = sqlx::query_scalar(
        "INSERT INTO flow_definitions (org_id, process_id, name) VALUES ($1, $2, 'X') RETURNING id",
    )
    .bind(&other_org)
    .bind(&other_pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let e_other: String = sqlx::query_scalar(
        "INSERT INTO flow_executions (org_id, flow_id, flow_version, triggered_by) VALUES ($1, $2, 1, 'manual') RETURNING id",
    )
    .bind(&other_org)
    .bind(&other_flow)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();

    // Anónimo 401; CLIENT 403.
    let (s, _) = ctx.request("GET", "/api/flow-executions", None, None).await;
    assert_eq!(s, 401);
    let (s, _) = ctx
        .request("GET", "/api/flow-executions", Some(&client), None)
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "GET",
            "/api/flow-executions?status=RARO",
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 400);

    // ADMIN ve las dos de su organización (más recientes primero), nunca la de otra.
    let (s, v) = ctx
        .request("GET", "/api/flow-executions", Some(&admin), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(ids(&v), vec![e_restricted.clone(), e_open.clone()]);
    assert!(!ids(&v).contains(&e_other));
    assert_eq!(v["items"][0]["flowName"], "Cron");
    assert_eq!(v["items"][0]["processTitle"], "Proceso cron");
    assert_eq!(v["items"][0]["processId"], json!(restricted_pid));

    // EDITOR y VIEWER sin el área no ven el flow restringido.
    for u in [&editor, &viewer] {
        let (s, v) = ctx
            .request("GET", "/api/flow-executions", Some(u), None)
            .await;
        assert_eq!(s, 200);
        assert_eq!(ids(&v), vec![e_open.clone()]);
        let (_, v) = ctx
            .request(
                "GET",
                &format!("/api/flow-executions?flowId={restricted_flow}"),
                Some(u),
                None,
            )
            .await;
        assert!(ids(&v).is_empty());
    }
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&area)
        .bind(&editor.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (_, v) = ctx
        .request("GET", "/api/flow-executions", Some(&editor), None)
        .await;
    assert_eq!(ids(&v).len(), 2);

    // Filtros y paginación.
    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/flow-executions?processId={open_pid}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(ids(&v), vec![e_open.clone()]);
    let (_, v) = ctx
        .request(
            "GET",
            "/api/flow-executions?status=PENDING&limit=1",
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(ids(&v), vec![e_restricted.clone()]);
    let cursor = v["nextCursor"].as_str().unwrap().to_string();
    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/flow-executions?status=PENDING&limit=1&cursor={cursor}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(ids(&v), vec![e_open]);
    assert!(v["nextCursor"].is_null());
    let (_, v) = ctx
        .request(
            "GET",
            "/api/flow-executions?status=COMPLETED",
            Some(&admin),
            None,
        )
        .await;
    assert!(ids(&v).is_empty());
}
