//! Motor de flows de punta a punta: set/condition/end, delay, tarea humana, http_request
//! (servidor local), reintentos, cancelación y concurrencia entre workers.
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).
#![cfg(feature = "test-support")]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};

use axum::Json;
use axum::routing::{get, post};
use kimeku_server::domain::flows::engine::{self, EngineOptions, RunOutcome};
use kimeku_server::jobs::flow_worker;
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

async fn process(ctx: &TestCtx) -> String {
    sqlx::query_scalar("INSERT INTO processes (org_id, title) VALUES ($1, 'P') RETURNING id")
        .bind(&ctx.org_id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
}

fn node(id: &str, t: &str, data: Value) -> Value {
    json!({"id": id, "type": t, "position": {"x": 0, "y": 0}, "data": data})
}
fn edge(id: &str, s: &str, t: &str) -> Value {
    json!({"id": id, "source": s, "target": t})
}
fn branch(id: &str, s: &str, t: &str, handle: &str) -> Value {
    json!({"id": id, "source": s, "target": t, "sourceHandle": handle})
}

async fn create(ctx: &TestCtx, u: &TestUser, nodes: Value, edges: Value) -> String {
    let pid = process(ctx).await;
    let (s, v) = ctx
        .request(
            "POST",
            "/api/flows",
            Some(u),
            Some(json!({"processId": pid, "name": "F", "nodes": nodes, "edges": edges})),
        )
        .await;
    assert_eq!(s, 201, "{v}");
    v["id"].as_str().unwrap().to_string()
}

async fn run(ctx: &TestCtx, u: &TestUser, flow: &str, input: Value) -> String {
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{flow}/run"),
            Some(u),
            Some(json!({"input": input})),
        )
        .await;
    assert_eq!(s, 202, "{v}");
    v["executionId"].as_str().unwrap().to_string()
}

async fn exec(ctx: &TestCtx, u: &TestUser, id: &str) -> Value {
    let (s, v) = ctx
        .request("GET", &format!("/api/flow-executions/{id}"), Some(u), None)
        .await;
    assert_eq!(s, 200, "{v}");
    v
}

fn node_status(e: &Value, node_id: &str) -> Vec<String> {
    e["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["nodeId"] == node_id)
        .map(|n| n["status"].as_str().unwrap().to_string())
        .collect()
}

async fn activity(ctx: &TestCtx, exec_id: &str) -> Vec<(String, String)> {
    sqlx::query_as(
        "SELECT action, actor_kind FROM activity_log WHERE entity_type = 'flow_execution' AND entity_id = $1 ORDER BY id",
    )
    .bind(exec_id)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap()
}

fn opts() -> EngineOptions {
    EngineOptions::for_tests()
}

fn condition_flow() -> (Value, Value) {
    (
        json!([
            node("start", "start", json!({})),
            node(
                "set",
                "set",
                json!({"values": {"total": "{{ input.amount }}", "msg": "Hola {{ input.name }}"}})
            ),
            node(
                "cond",
                "condition",
                json!({"path": "vars.total", "op": "gt", "value": 100})
            ),
            node(
                "big",
                "end",
                json!({"output": {"kind": "big", "total": "{{ vars.total }}", "msg": "{{ vars.msg }}"}})
            ),
            node("small", "end", json!({"output": {"kind": "small"}})),
            node("nota", "note", json!({"text": "documentación"}))
        ]),
        json!([
            edge("e1", "start", "set"),
            edge("e2", "set", "cond"),
            branch("e3", "cond", "big", "true"),
            branch("e4", "cond", "small", "false")
        ]),
    )
}

#[tokio::test]
async fn end_to_end_set_condition_end() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let (nodes, edges) = condition_flow();
    let flow = create(&ctx, &editor, nodes, edges).await;

    // VIEWER no ejecuta
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flows/{flow}/run"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 403);

    let e1 = run(&ctx, &editor, &flow, json!({"amount": 150, "name": "Ana"})).await;
    let e2 = run(&ctx, &editor, &flow, json!({"amount": 5})).await;
    let done = flow_worker::drain(&ctx.state, "w1", &opts()).await.unwrap();
    assert_eq!(done.len(), 2);
    assert!(
        done.iter().all(|(_, o)| *o == RunOutcome::Completed),
        "{done:?}"
    );

    let v = exec(&ctx, &viewer, &e1).await;
    assert_eq!(v["status"], "COMPLETED", "{v}");
    assert_eq!(
        v["output"],
        json!({"kind": "big", "total": 150, "msg": "Hola Ana"})
    );
    assert_eq!(node_status(&v, "big"), ["COMPLETED"]);
    assert_eq!(node_status(&v, "small"), ["SKIPPED"]);
    assert!(
        node_status(&v, "nota").is_empty(),
        "las notas sueltas no se ejecutan"
    );
    let cond = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["nodeId"] == "cond")
        .unwrap();
    assert_eq!(cond["output"], json!({"result": true}));
    assert_eq!(cond["input"]["actual"], 150);
    assert!(v["startedAt"].is_string() && v["finishedAt"].is_string());

    let v = exec(&ctx, &viewer, &e2).await;
    assert_eq!(v["status"], "COMPLETED");
    assert_eq!(v["output"], json!({"kind": "small"}));
    assert_eq!(node_status(&v, "big"), ["SKIPPED"]);

    let acts = activity(&ctx, &e1).await;
    let names: Vec<&str> = acts.iter().map(|a| a.0.as_str()).collect();
    assert_eq!(
        names,
        ["created", "execution_started", "execution_completed"]
    );
    assert_eq!(acts[0].1, "user");
    assert_eq!(acts[1].1, "system");

    // la ejecución usa la versión exacta disparada aunque el flow cambie después
    let e3 = run(&ctx, &editor, &flow, json!({"amount": 500})).await;
    let (nodes2, edges2) = (
        json!([
            node("start", "start", json!({})),
            node("fin", "end", json!({"output": "v2"}))
        ]),
        json!([edge("x", "start", "fin")]),
    );
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{flow}"),
            Some(&editor),
            Some(json!({"name": "F", "nodes": nodes2, "edges": edges2})),
        )
        .await;
    assert_eq!(s, 200);
    flow_worker::drain(&ctx.state, "w1", &opts()).await.unwrap();
    let v = exec(&ctx, &viewer, &e3).await;
    assert_eq!(v["flowVersion"], 1);
    assert_eq!(v["output"]["kind"], "big");

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/flows/{flow}/executions?status=COMPLETED&limit=2"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    assert!(v["nextCursor"].is_string());
}

#[tokio::test]
async fn delay_reschedules_execution() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let flow = create(
        &ctx,
        &editor,
        json!([
            node("start", "start", json!({})),
            node("wait", "delay", json!({"amount": 2, "unit": "hours"})),
            node("end", "end", json!({}))
        ]),
        json!([edge("1", "start", "wait"), edge("2", "wait", "end")]),
    )
    .await;
    let id = run(&ctx, &editor, &flow, Value::Null).await;
    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Paused);
    let (status, locked, secs): (String, Option<String>, f64) = sqlx::query_as(
        "SELECT status, locked_by, extract(epoch FROM run_after - now())::float8 FROM flow_executions WHERE id = $1",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(status, "RUNNING");
    assert!(locked.is_none());
    assert!(secs > 7000.0 && secs <= 7200.0, "{secs}");
    // no está lista todavía
    assert!(
        flow_worker::run_once(&ctx.state, "w1", &opts())
            .await
            .unwrap()
            .is_none()
    );
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(node_status(&v, "wait"), ["RUNNING"]);
    assert!(v["nodes"][1]["input"]["resumeAt"].is_string());

    // simula que pasó el tiempo
    sqlx::query("UPDATE flow_executions SET run_after = now() WHERE id = $1")
        .bind(&id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE flow_node_executions SET input = jsonb_set(input, '{resumeAtMs}', '0') WHERE execution_id = $1 AND node_id = 'wait'")
        .bind(&id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Completed);
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(v["status"], "COMPLETED");
    assert_eq!(node_status(&v, "wait"), ["COMPLETED"]);
}

#[tokio::test]
async fn human_task_pauses_and_resumes() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let other_editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let flow = create(
        &ctx,
        &editor,
        json!([
            node("start", "start", json!({})),
            node("ok", "human_task", json!({"instructions": "Revisa el pedido", "assigneeUserId": editor.id})),
            node("end", "end", json!({"output": {"approved": "{{ nodes.ok.output.approved }}", "by": "{{ nodes.ok.completedBy }}"}}))
        ]),
        json!([edge("1", "start", "ok"), edge("2", "ok", "end")]),
    )
    .await;
    let id = run(&ctx, &editor, &flow, Value::Null).await;
    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Paused);
    let v = exec(&ctx, &viewer, &id).await;
    assert_eq!(v["status"], "WAITING_INPUT");
    assert_eq!(node_status(&v, "ok"), ["WAITING_INPUT"]);
    // nada que hacer para el worker
    assert!(
        flow_worker::run_once(&ctx.state, "w1", &opts())
            .await
            .unwrap()
            .is_none()
    );

    let uri = format!("/api/flow-executions/{id}/nodes/ok/complete");
    let body = json!({"output": {"approved": true}, "comment": "todo bien"});
    let (s, _) = ctx.request("POST", &uri, None, Some(body.clone())).await;
    assert_eq!(s, 401);
    let (s, _) = ctx
        .request("POST", &uri, Some(&viewer), Some(body.clone()))
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request("POST", &uri, Some(&other_editor), Some(body.clone()))
        .await;
    assert_eq!(s, 403, "solo el asignado (o un ADMIN)");
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flow-executions/{id}/nodes/start/complete"),
            Some(&editor),
            Some(body.clone()),
        )
        .await;
    assert_eq!(s, 404);
    let (s, v) = ctx
        .request("POST", &uri, Some(&editor), Some(body.clone()))
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["status"], "RUNNING");
    let (s, _) = ctx
        .request("POST", &uri, Some(&admin), Some(body.clone()))
        .await;
    assert_eq!(s, 409, "ya no espera respuesta");

    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Completed);
    let v = exec(&ctx, &viewer, &id).await;
    assert_eq!(v["status"], "COMPLETED");
    assert_eq!(v["output"], json!({"approved": true, "by": editor.id}));
    let ok = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["nodeId"] == "ok")
        .unwrap();
    assert_eq!(ok["completedBy"], json!(editor.id));
    assert_eq!(ok["output"]["comment"], "todo bien");

    let acts = activity(&ctx, &id).await;
    assert!(
        acts.contains(&("human_task_completed".into(), "user".into())),
        "{acts:?}"
    );
}

#[tokio::test]
async fn cancel_stops_execution() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let flow = create(
        &ctx,
        &editor,
        json!([
            node("start", "start", json!({})),
            node("h", "human_task", json!({})),
            node("end", "end", json!({}))
        ]),
        json!([edge("1", "start", "h"), edge("2", "h", "end")]),
    )
    .await;
    let id = run(&ctx, &editor, &flow, Value::Null).await;
    flow_worker::drain(&ctx.state, "w1", &opts()).await.unwrap();
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flow-executions/{id}/cancel"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/flow-executions/{id}/cancel"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["status"], "CANCELLED");
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flow-executions/{id}/cancel"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 409);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flow-executions/{id}/nodes/h/complete"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 409);
    assert!(
        flow_worker::run_once(&ctx.state, "w1", &opts())
            .await
            .unwrap()
            .is_none()
    );
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(node_status(&v, "h"), ["SKIPPED"]);

    // cancelación entre nodos: el worker con el lease la respeta (fencing)
    let id2 = run(&ctx, &editor, &flow, Value::Null).await;
    let claimed = engine::claim(&ctx.state.pool, "w9", 60)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(claimed.id, id2);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flow-executions/{id2}/cancel"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let o = engine::run(&ctx.state.pool, &ctx.state.keyring, &opts(), "w9", &claimed)
        .await
        .unwrap();
    assert_eq!(o, RunOutcome::Abandoned);
    let v = exec(&ctx, &editor, &id2).await;
    assert_eq!(v["status"], "CANCELLED");
    assert!(v["nodes"].as_array().unwrap().is_empty());
    let acts = activity(&ctx, &id2).await;
    assert!(acts.iter().any(|a| a.0 == "execution_cancelled"));
}

/// Servidor HTTP local para los nodos http_request.
async fn test_server() -> (String, Arc<AtomicU32>) {
    let hits = Arc::new(AtomicU32::new(0));
    let h1 = hits.clone();
    let app = axum::Router::new()
        .route(
            "/echo",
            post(
                |headers: axum::http::HeaderMap, Json(body): Json<Value>| async move {
                    Json(json!({
                        "received": body,
                        "auth": headers.get("authorization").and_then(|v| v.to_str().ok()),
                    }))
                },
            ),
        )
        .route(
            "/flaky",
            get(move || {
                let h = h1.clone();
                async move {
                    if h.fetch_add(1, Ordering::SeqCst) == 0 {
                        (
                            axum::http::StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({"err": 1})),
                        )
                    } else {
                        (axum::http::StatusCode::OK, Json(json!({"ok": true})))
                    }
                }
            }),
        )
        .route("/big", get(|| async { "x".repeat(2 * 1024 * 1024) }))
        .route(
            "/cookie",
            get(|| async {
                (
                    [
                        (
                            axum::http::header::SET_COOKIE,
                            "session=upstream-secret; HttpOnly",
                        ),
                        (axum::http::header::WWW_AUTHENTICATE, "Bearer realm=x"),
                        (
                            axum::http::HeaderName::from_static("x-api-token"),
                            "tok-upstream",
                        ),
                    ],
                    Json(json!({"ok": true})),
                )
            }),
        )
        .route(
            "/redirect",
            get(|| async {
                axum::response::Redirect::temporary("http://169.254.169.254/latest/meta-data/")
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://127.0.0.1:{}", addr.port()), hits)
}

fn http_flow(url: &str, retries: u8) -> (Value, Value) {
    (
        json!([
            node("start", "start", json!({})),
            node(
                "call",
                "http_request",
                json!({
                    "method": "POST",
                    "url": url,
                    "headers": {"Authorization": "Bearer {{ input.secret }}"},
                    "body": {"amount": "{{ input.amount }}"},
                    "timeoutSecs": 5,
                    "retries": retries
                })
            ),
            node("end", "end", json!({"output": "{{ nodes.call.body }}"}))
        ]),
        json!([edge("1", "start", "call"), edge("2", "call", "end")]),
    )
}

#[tokio::test]
async fn http_request_with_local_server_and_ssrf() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let (base, hits) = test_server().await;

    let (n, e) = http_flow(&format!("{base}/echo"), 0);
    let flow = create(&ctx, &editor, n, e).await;
    let id = run(
        &ctx,
        &editor,
        &flow,
        json!({"amount": 7, "secret": "s3cr3t"}),
    )
    .await;
    // Tras la petición HTTP el worker cede el turno (vuelve a la cola lista) y la siguiente
    // reclamación termina la ejecución.
    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Yielded);
    let (status, locked): (String, Option<String>) =
        sqlx::query_as("SELECT status, locked_by FROM flow_executions WHERE id = $1")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(status, "RUNNING");
    assert!(locked.is_none(), "el lease se suelta al ceder el turno");
    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Completed);
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(
        v["output"],
        json!({"received": {"amount": 7}, "auth": "Bearer s3cr3t"})
    );
    let call = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["nodeId"] == "call")
        .unwrap();
    assert_eq!(call["output"]["status"], 200);
    assert_eq!(call["input"]["headerNames"], json!(["Authorization"]));
    // los valores de cabeceras (secretos) no quedan registrados
    assert!(
        !call["input"].to_string().contains("s3cr3t"),
        "{}",
        call["input"]
    );

    // Con la política de producción el mismo destino (127.0.0.1) se bloquea.
    let id = run(&ctx, &editor, &flow, json!({"amount": 1})).await;
    let r = flow_worker::run_once(&ctx.state, "w1", &EngineOptions::default())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Failed);
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(v["status"], "FAILED");
    assert!(v["error"].as_str().unwrap().contains("no permitido"), "{v}");
    let acts = activity(&ctx, &id).await;
    assert!(acts.iter().any(|a| a.0 == "execution_failed"));

    // Nombre DNS que resuelve a loopback: también bloqueado en producción.
    let port = base.rsplit(':').next().unwrap();
    let (n, e) = http_flow(&format!("http://localhost:{port}/echo"), 0);
    let flow_dns = create(&ctx, &editor, n, e).await;
    let id = run(&ctx, &editor, &flow_dns, json!({})).await;
    let r = flow_worker::run_once(&ctx.state, "w1", &EngineOptions::default())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Failed);
    assert!(
        exec(&ctx, &editor, &id).await["error"]
            .as_str()
            .unwrap()
            .contains("no permitido")
    );

    // Reintentos con espera exponencial: el primer intento devuelve 503.
    let flaky = create(
        &ctx,
        &editor,
        json!([
            node("start", "start", json!({})),
            node(
                "call",
                "http_request",
                json!({"method": "GET", "url": format!("{base}/flaky"), "retries": 2})
            ),
            node("end", "end", json!({}))
        ]),
        json!([edge("1", "start", "call"), edge("2", "call", "end")]),
    )
    .await;
    let id = run(&ctx, &editor, &flaky, Value::Null).await;
    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Paused);
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Yielded);
    let r = flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(r.1, RunOutcome::Completed);
    assert_eq!(hits.load(Ordering::SeqCst), 2);
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(node_status(&v, "call"), ["FAILED", "COMPLETED"]);
    let attempts: Vec<i64> = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["nodeId"] == "call")
        .map(|n| n["attempt"].as_i64().unwrap())
        .collect();
    assert_eq!(attempts, [1, 2]);

    // Respuesta > 1 MiB → fallo.
    let big = create(
        &ctx,
        &editor,
        json!([
            node("start", "start", json!({})),
            node(
                "call",
                "http_request",
                json!({"method": "GET", "url": format!("{base}/big")})
            ),
            node("end", "end", json!({}))
        ]),
        json!([edge("1", "start", "call"), edge("2", "call", "end")]),
    )
    .await;
    let id = run(&ctx, &editor, &big, Value::Null).await;
    flow_worker::run_once(&ctx.state, "w1", &opts())
        .await
        .unwrap();
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(v["status"], "FAILED");
    assert!(v["error"].as_str().unwrap().contains("1 MiB"), "{v}");

    // Las redirecciones no se siguen: el 3xx (hacia 169.254.169.254) se devuelve tal cual.
    let redir = create(
        &ctx,
        &editor,
        json!([
            node("start", "start", json!({})),
            node(
                "call",
                "http_request",
                json!({"method": "GET", "url": format!("{base}/redirect")})
            ),
            node("end", "end", json!({}))
        ]),
        json!([edge("1", "start", "call"), edge("2", "call", "end")]),
    )
    .await;
    let id = run(&ctx, &editor, &redir, Value::Null).await;
    flow_worker::drain(&ctx.state, "w1", &opts()).await.unwrap();
    let v = exec(&ctx, &editor, &id).await;
    let call = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["nodeId"] == "call")
        .unwrap();
    assert_eq!(call["output"]["status"], 307, "{v}");
    assert_eq!(v["status"], "COMPLETED");
}

#[tokio::test]
async fn two_workers_never_run_the_same_execution() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let (nodes, edges) = condition_flow();
    let flow = create(&ctx, &editor, nodes, edges).await;
    let mut ids = Vec::new();
    for i in 0..12 {
        ids.push(run(&ctx, &editor, &flow, json!({"amount": i * 20})).await);
    }

    // Reclamación exclusiva: con el lease vigente nadie más la toma.
    let a = engine::claim(&ctx.state.pool, "wa", 60)
        .await
        .unwrap()
        .unwrap();
    let b = engine::claim(&ctx.state.pool, "wb", 60)
        .await
        .unwrap()
        .unwrap();
    assert_ne!(a.id, b.id);
    // Un worker que no tiene el lease no puede escribir (fencing).
    let stolen = engine::Claimed { ..a.clone() };
    assert_eq!(
        engine::run(
            &ctx.state.pool,
            &ctx.state.keyring,
            &opts(),
            "intruso",
            &stolen
        )
        .await
        .unwrap(),
        RunOutcome::Abandoned
    );
    engine::run(&ctx.state.pool, &ctx.state.keyring, &opts(), "wa", &a)
        .await
        .unwrap();
    engine::run(&ctx.state.pool, &ctx.state.keyring, &opts(), "wb", &b)
        .await
        .unwrap();

    let s1 = ctx.state.clone();
    let s2 = ctx.state.clone();
    let t1 = tokio::spawn(async move {
        flow_worker::drain(&s1, "w1", &EngineOptions::for_tests())
            .await
            .unwrap()
    });
    let t2 = tokio::spawn(async move {
        flow_worker::drain(&s2, "w2", &EngineOptions::for_tests())
            .await
            .unwrap()
    });
    let (r1, r2) = (t1.await.unwrap(), t2.await.unwrap());
    let mut all: Vec<String> = r1
        .iter()
        .chain(r2.iter())
        .map(|(id, _)| id.clone())
        .collect();
    all.push(a.id.clone());
    all.push(b.id.clone());
    all.sort();
    let mut expected = ids.clone();
    expected.sort();
    assert_eq!(
        all, expected,
        "cada ejecución se procesó exactamente una vez"
    );

    // Ningún nodo se ejecutó dos veces.
    let dup: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM (SELECT execution_id, node_id FROM flow_node_executions
          GROUP BY execution_id, node_id HAVING count(*) > 1) d",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(dup, 0);
    let pending: i64 =
        sqlx::query_scalar("SELECT count(*) FROM flow_executions WHERE status <> 'COMPLETED'")
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(pending, 0);
    let attempts: Vec<i32> = sqlx::query_scalar("SELECT attempts FROM flow_executions")
        .fetch_all(&ctx.state.pool)
        .await
        .unwrap();
    assert!(attempts.iter().all(|a| *a == 1), "{attempts:?}");
}

#[tokio::test]
async fn webhook_triggered_execution_runs_end_to_end() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let (nodes, edges) = condition_flow();
    let flow = create(&ctx, &editor, nodes, edges).await;
    let (_, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{flow}/webhook-token"),
            Some(&editor),
            None,
        )
        .await;
    let token = v["token"].as_str().unwrap();
    let req = axum::http::Request::builder()
        .method("POST")
        .uri(format!("/api/webhooks/flows/{flow}"))
        .header("content-type", "application/json")
        .header("X-Kimeku-Webhook-Token", token)
        .body(axum::body::Body::from(
            r#"{"amount": 1000, "name": "Webhook"}"#,
        ))
        .unwrap();
    let resp = ctx.raw(req).await;
    assert_eq!(resp.status(), 202);
    let body: Value = serde_json::from_slice(
        &axum::body::to_bytes(resp.into_body(), 1 << 20)
            .await
            .unwrap(),
    )
    .unwrap();
    let id = body["executionId"].as_str().unwrap();
    flow_worker::drain(&ctx.state, "w1", &opts()).await.unwrap();
    let v = exec(&ctx, &editor, id).await;
    assert_eq!(v["status"], "COMPLETED");
    assert_eq!(v["output"]["msg"], "Hola Webhook");
    let acts = activity(&ctx, id).await;
    assert_eq!(acts[0], ("created".to_string(), "system".to_string()));
}

#[tokio::test]
async fn background_worker_wakes_on_notify() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let (nodes, edges) = condition_flow();
    let flow = create(&ctx, &editor, nodes, edges).await;
    flow_worker::spawn_with(ctx.state.clone(), EngineOptions::for_tests());
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let id = run(&ctx, &editor, &flow, json!({"amount": 1})).await;
    let mut status = String::new();
    for _ in 0..50 {
        status = sqlx::query_scalar("SELECT status FROM flow_executions WHERE id = $1")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
        if status == "COMPLETED" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(status, "COMPLETED");
}

#[tokio::test]
async fn http_output_keeps_only_safe_response_headers() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let (base, _) = test_server().await;
    let flow = create(
        &ctx,
        &editor,
        json!([
            node("start", "start", json!({})),
            node(
                "call",
                "http_request",
                json!({"method": "GET", "url": format!("{base}/cookie")})
            ),
            node("end", "end", json!({"output": "{{ nodes.call }}"}))
        ]),
        json!([edge("1", "start", "call"), edge("2", "call", "end")]),
    )
    .await;
    let id = run(&ctx, &editor, &flow, Value::Null).await;
    flow_worker::drain(&ctx.state, "w1", &opts()).await.unwrap();
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(v["status"], "COMPLETED", "{v}");
    let call = v["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["nodeId"] == "call")
        .unwrap()
        .clone();
    let headers = call["output"]["headers"].as_object().unwrap();
    assert!(headers.contains_key("content-type"), "{headers:?}");
    assert_eq!(call["output"]["body"], json!({"ok": true}));
    let all = v.to_string();
    for leak in ["upstream-secret", "tok-upstream", "realm", "set-cookie"] {
        assert!(!all.contains(leak), "{leak} en {all}");
    }
    let ctx_json: Value = sqlx::query_scalar("SELECT context FROM flow_executions WHERE id = $1")
        .bind(&id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert!(!ctx_json.to_string().contains("upstream-secret"));
}

#[tokio::test]
async fn http_headers_are_decrypted_only_by_the_engine() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let (base, _) = test_server().await;
    let (n, e) = http_flow(&format!("{base}/echo"), 0);
    let flow = create(&ctx, &editor, n, e).await;
    // Guardado cifrado.
    let stored: Value = sqlx::query_scalar("SELECT nodes FROM flow_definitions WHERE id = $1")
        .bind(&flow)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert!(stored.to_string().contains("enc:v2:"), "{stored}");
    assert!(!stored.to_string().contains("Bearer"), "{stored}");
    let id = run(&ctx, &editor, &flow, json!({"amount": 1, "secret": "abc"})).await;
    flow_worker::drain(&ctx.state, "w1", &opts()).await.unwrap();
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(v["output"]["auth"], "Bearer abc", "{v}");

    // Un valor cifrado con otra clave no se puede descifrar: el nodo falla sin enviar nada.
    let other = kimeku_core::crypto::Keyring::new(vec![
        kimeku_core::crypto::EncryptionKey::new(
            "zz",
            &kimeku_core::crypto::EncryptionKey::generate_b64(),
        )
        .unwrap(),
    ]);
    let bad = other.encrypt("Bearer x").unwrap();
    sqlx::query(
        "UPDATE flow_versions SET nodes = jsonb_set(nodes, '{1,data,headers,Authorization}', jsonb_build_object('enc', $2::text))
          WHERE flow_id = $1",
    )
    .bind(&flow)
    .bind(&bad)
    .execute(&ctx.state.pool)
    .await
    .unwrap();
    let id = run(&ctx, &editor, &flow, json!({})).await;
    flow_worker::drain(&ctx.state, "w1", &opts()).await.unwrap();
    let v = exec(&ctx, &editor, &id).await;
    assert_eq!(v["status"], "FAILED", "{v}");
    assert!(v["error"].as_str().unwrap().contains("descifrar"), "{v}");
}

#[tokio::test]
async fn claim_limits_running_executions_per_org() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let (nodes, edges) = condition_flow();
    let flow = create(&ctx, &editor, nodes, edges).await;
    for i in 0..4 {
        run(&ctx, &editor, &flow, json!({"amount": i})).await;
    }
    let a = engine::claim(&ctx.state.pool, "wa", 60).await.unwrap();
    let b = engine::claim(&ctx.state.pool, "wb", 60).await.unwrap();
    assert!(a.is_some() && b.is_some());
    // La organización ya tiene MAX_RUNNING_PER_ORG ejecuciones con lease vigente.
    assert_eq!(engine::MAX_RUNNING_PER_ORG, 2);
    let c = engine::claim(&ctx.state.pool, "wc", 60).await.unwrap();
    assert!(
        c.is_none(),
        "no se reclama una tercera de la misma organización"
    );
    // Al terminar una, se libera el cupo.
    let a = a.unwrap();
    let o = engine::run(&ctx.state.pool, &ctx.state.keyring, &opts(), "wa", &a)
        .await
        .unwrap();
    assert_eq!(o, RunOutcome::Completed);
    let c = engine::claim(&ctx.state.pool, "wc", 60).await.unwrap();
    assert!(c.is_some());
}
