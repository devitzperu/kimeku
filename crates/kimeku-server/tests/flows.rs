//! Flows: CRUD, permisos, validación del grafo, versiones (diff/restaurar) y webhook.
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).
#![cfg(feature = "test-support")]

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

async fn process(ctx: &TestCtx, org_id: &str, created_by: Option<&str>) -> String {
    sqlx::query_scalar(
        "INSERT INTO processes (org_id, title, created_by) VALUES ($1, 'Proceso', $2) RETURNING id",
    )
    .bind(org_id)
    .bind(created_by)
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

fn simple_graph() -> (Value, Value) {
    (
        json!([
            node("start", "start", json!({"label": "Inicio"})),
            node(
                "set1",
                "set",
                json!({"values": {"total": "{{ input.amount }}"}})
            ),
            node("end", "end", json!({}))
        ]),
        json!([edge("e1", "start", "set1"), edge("e2", "set1", "end")]),
    )
}

async fn create_flow(ctx: &TestCtx, u: &TestUser, process_id: &str) -> Value {
    let (nodes, edges) = simple_graph();
    let (s, v) = ctx
        .request(
            "POST",
            "/api/flows",
            Some(u),
            Some(json!({"processId": process_id, "name": "Flow A", "nodes": nodes, "edges": edges, "note": "inicial"})),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v
}

/// Usuario de otra organización.
async fn other_org_user(ctx: &TestCtx, role: &str) -> (String, TestUser) {
    let org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', 'otra') RETURNING id",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, role) VALUES ($1, 'X', 'x@otra.local', $2) RETURNING id",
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

#[tokio::test]
async fn crud_permissions_and_activity() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let client_id = ctx.client("ACME").await;
    let client = ctx.user("CLIENT", Some(&client_id)).await;
    let pid = process(&ctx, &ctx.org_id, None).await;
    let (nodes, edges) = simple_graph();
    let body = json!({"processId": pid, "name": "F", "nodes": nodes, "edges": edges});

    // anónimo
    let (s, _) = ctx.request("GET", "/api/flows", None, None).await;
    assert_eq!(s, 401);
    let (s, _) = ctx
        .request("POST", "/api/flows", None, Some(body.clone()))
        .await;
    assert_eq!(s, 401);
    // VIEWER no crea
    let (s, _) = ctx
        .request("POST", "/api/flows", Some(&viewer), Some(body.clone()))
        .await;
    assert_eq!(s, 403);
    // proceso inexistente
    let mut bad = body.clone();
    bad["processId"] = json!("no-existe");
    let (s, _) = ctx
        .request("POST", "/api/flows", Some(&editor), Some(bad))
        .await;
    assert_eq!(s, 404);

    let flow = create_flow(&ctx, &editor, &pid).await;
    let id = flow["id"].as_str().unwrap().to_string();
    assert_eq!(flow["version"], 1);
    assert_eq!(flow["hasWebhook"], false);
    assert_eq!(flow["nodes"][0]["type"], "start");

    // lectura
    let (s, v) = ctx
        .request("GET", &format!("/api/flows/{id}"), Some(&viewer), None)
        .await;
    assert_eq!(s, 200, "{v}");
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/flows?processId={pid}"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["items"].as_array().unwrap().len(), 1);
    // CLIENT: nunca ve flows
    let (s, _) = ctx
        .request("GET", &format!("/api/flows/{id}"), Some(&client), None)
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx.request("GET", "/api/flows", Some(&client), None).await;
    assert_eq!(s, 403);
    // otra organización
    let (_, other) = other_org_user(&ctx, "ADMIN").await;
    let (s, _) = ctx
        .request("GET", &format!("/api/flows/{id}"), Some(&other), None)
        .await;
    assert_eq!(s, 404);
    let (s, v) = ctx.request("GET", "/api/flows", Some(&other), None).await;
    assert_eq!(s, 200);
    assert!(v["items"].as_array().unwrap().is_empty());
    let (s, _) = ctx
        .request("DELETE", &format!("/api/flows/{id}"), Some(&other), None)
        .await;
    assert_eq!(s, 404);

    // VIEWER no edita
    let upd = json!({"name": "F2", "nodes": flow["nodes"], "edges": flow["edges"]});
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{id}"),
            Some(&viewer),
            Some(upd.clone()),
        )
        .await;
    assert_eq!(s, 403);

    // activar/desactivar
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/deactivate"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["active"], false);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/run"),
            Some(&editor),
            Some(json!({})),
        )
        .await;
    assert_eq!(s, 409);
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/activate"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["active"], true);

    // borrar: solo ADMIN
    let (s, _) = ctx
        .request("DELETE", &format!("/api/flows/{id}"), Some(&editor), None)
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/flows/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, 204);
    let (s, _) = ctx
        .request("GET", &format!("/api/flows/{id}"), Some(&admin), None)
        .await;
    assert_eq!(s, 404);

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM activity_log WHERE entity_type = 'flow' AND entity_id = $1 ORDER BY id",
    )
    .bind(&id)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(actions, ["created", "deactivated", "activated", "deleted"]);
}

#[tokio::test]
async fn areas_restrict_flow_visibility() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let pid = process(&ctx, &ctx.org_id, Some(&admin.id)).await;
    let flow = create_flow(&ctx, &admin, &pid).await;
    let id = flow["id"].as_str().unwrap();
    let area: String =
        sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Finanzas') RETURNING id")
            .bind(&ctx.org_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    sqlx::query("INSERT INTO process_areas (process_id, area_id) VALUES ($1, $2)")
        .bind(&pid)
        .bind(&area)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, _) = ctx
        .request("GET", &format!("/api/flows/{id}"), Some(&editor), None)
        .await;
    assert_eq!(s, 404);
    let (s, v) = ctx.request("GET", "/api/flows", Some(&editor), None).await;
    assert_eq!(s, 200);
    assert!(v["items"].as_array().unwrap().is_empty());
    let (s, _) = ctx
        .request("POST", &format!("/api/flows/{id}/run"), Some(&editor), None)
        .await;
    assert_eq!(s, 404);
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&area)
        .bind(&editor.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, _) = ctx
        .request("GET", &format!("/api/flows/{id}"), Some(&editor), None)
        .await;
    assert_eq!(s, 200);
}

#[tokio::test]
async fn graph_validation_on_save() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let pid = process(&ctx, &ctx.org_id, None).await;
    let post = |nodes: Value, edges: Value| json!({"processId": pid, "name": "X", "nodes": nodes, "edges": edges});
    let cases = [
        // ciclo
        post(
            json!([
                node("s", "start", json!({})),
                node("a", "set", json!({"values": {"x": 1}})),
                node("b", "set", json!({"values": {"y": 1}})),
                node("e", "end", json!({}))
            ]),
            json!([
                edge("1", "s", "a"),
                edge("2", "a", "b"),
                edge("3", "b", "a"),
                edge("4", "b", "e")
            ]),
        ),
        // sin start
        post(json!([node("e", "end", json!({}))]), json!([])),
        // dos start
        post(
            json!([
                node("s", "start", json!({})),
                node("s2", "start", json!({})),
                node("e", "end", json!({}))
            ]),
            json!([edge("1", "s", "e"), edge("2", "s2", "e")]),
        ),
        // sin end
        post(json!([node("s", "start", json!({}))]), json!([])),
        // arista a nodo inexistente
        post(
            json!([node("s", "start", json!({})), node("e", "end", json!({}))]),
            json!([edge("1", "s", "fantasma")]),
        ),
        // ids repetidos
        post(
            json!([node("s", "start", json!({})), node("s", "end", json!({}))]),
            json!([]),
        ),
        // campo desconocido / código
        post(
            json!([
                node("s", "start", json!({})),
                node("x", "set", json!({"values": {"a": 1}, "code": "x"})),
                node("e", "end", json!({}))
            ]),
            json!([edge("1", "s", "x"), edge("2", "x", "e")]),
        ),
        // tipo legado "script" no permitido
        post(
            json!([
                node("s", "start", json!({})),
                node("x", "script", json!({"code": "rm -rf /"})),
                node("e", "end", json!({}))
            ]),
            json!([edge("1", "s", "x"), edge("2", "x", "e")]),
        ),
        // http con esquema no permitido
        post(
            json!([
                node("s", "start", json!({})),
                node(
                    "h",
                    "http_request",
                    json!({"method": "GET", "url": "file:///etc/passwd"})
                ),
                node("e", "end", json!({}))
            ]),
            json!([edge("1", "s", "h"), edge("2", "h", "e")]),
        ),
    ];
    for c in cases {
        let (s, v) = ctx
            .request("POST", "/api/flows", Some(&editor), Some(c.clone()))
            .await;
        assert_eq!(s, 400, "debería rechazarse: {c} → {v}");
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM flow_definitions")
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn versions_diff_and_restore() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let pid = process(&ctx, &ctx.org_id, None).await;
    let flow = create_flow(&ctx, &editor, &pid).await;
    let id = flow["id"].as_str().unwrap().to_string();
    let v1_nodes = flow["nodes"].clone();

    // v2: cambia set1, añade un nodo condition y quita la arista e2
    let nodes2 = json!([
        node("start", "start", json!({"label": "Inicio"})),
        node("set1", "set", json!({"values": {"total": 0}})),
        node(
            "cond",
            "condition",
            json!({"path": "vars.total", "op": "gt", "value": 10})
        ),
        node("end", "end", json!({}))
    ]);
    let edges2 = json!([
        edge("e1", "start", "set1"),
        edge("e3", "set1", "cond"),
        {"id": "e4", "source": "cond", "target": "end", "sourceHandle": "true"},
        {"id": "e5", "source": "cond", "target": "end", "sourceHandle": "false"}
    ]);
    let (s, v) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{id}"),
            Some(&editor),
            Some(json!({"name": "Flow A", "nodes": nodes2, "edges": edges2, "note": "añade condición", "expectedVersion": 1})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["version"], 2);
    assert_eq!(v["versionNote"], "añade condición");
    // conflicto de versión
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{id}"),
            Some(&editor),
            Some(json!({"name": "Otro", "nodes": nodes2, "edges": edges2, "expectedVersion": 1})),
        )
        .await;
    assert_eq!(s, 409);
    // sin cambios: no crea versión
    let (s, v) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{id}"),
            Some(&editor),
            Some(json!({"name": "Flow A", "nodes": nodes2, "edges": edges2})),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["version"], 2);
    // v3: renombra
    let (s, v) = ctx
        .request(
            "PUT",
            &format!("/api/flows/{id}"),
            Some(&editor),
            Some(json!({"name": "Flow B", "nodes": nodes2, "edges": edges2})),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["version"], 3);

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/flows/{id}/versions"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let versions: Vec<i64> = v
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["version"].as_i64().unwrap())
        .collect();
    assert_eq!(versions, [3, 2, 1]);
    assert_eq!(v[0]["current"], true);
    assert_eq!(v[2]["note"], "inicial");
    assert_eq!(v[2]["editedBy"], json!(editor.id));

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/flows/{id}/versions/1"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["nodes"], v1_nodes);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/flows/{id}/versions/99"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 404);

    let (s, d) = ctx
        .request(
            "GET",
            &format!("/api/flows/{id}/diff?from=1&to=2"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["nodes"]["added"].as_array().unwrap().len(), 1);
    assert_eq!(d["nodes"]["added"][0]["id"], "cond");
    assert_eq!(d["nodes"]["changed"][0]["id"], "set1");
    assert!(d["nodes"]["removed"].as_array().unwrap().is_empty());
    let removed_edges: Vec<&str> = d["edges"]["removed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert_eq!(removed_edges, ["e2"]);
    assert_eq!(d["edges"]["added"].as_array().unwrap().len(), 3);
    let (_, d) = ctx
        .request(
            "GET",
            &format!("/api/flows/{id}/diff?from=2"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(d["to"], 3);
    assert_eq!(d["nameChanged"], true);
    assert!(d["nodes"]["changed"].as_array().unwrap().is_empty());

    // restaurar: VIEWER no puede
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/versions/1/restore"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/versions/1/restore"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["version"], 4);
    assert_eq!(v["name"], "Flow A");
    assert_eq!(v["nodes"], v1_nodes);
    assert_eq!(v["versionNote"], "Restaurada desde la versión 1");

    // trazabilidad
    let rows: Vec<(String, Option<Value>)> = sqlx::query_as(
        "SELECT action, after FROM activity_log WHERE entity_type = 'flow' AND entity_id = $1 ORDER BY id",
    )
    .bind(&id)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap();
    let actions: Vec<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    assert_eq!(actions, ["created", "updated", "updated", "restored"]);
    let first_update = rows[1].1.as_ref().unwrap();
    assert_eq!(
        first_update["changes"]["nodes"],
        json!({"added": 1, "removed": 0, "changed": 1})
    );
    assert_eq!(
        first_update["changes"]["edges"],
        json!({"added": 3, "removed": 1, "changed": 0})
    );
    assert_eq!(rows[3].1.as_ref().unwrap()["restoredFrom"], 1);
}

async fn webhook(ctx: &TestCtx, uri: &str, token: Option<&str>, body: &str) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(t) = token {
        b = b.header("X-Kimeku-Webhook-Token", t);
    }
    let resp = ctx.raw(b.body(Body::from(body.to_string())).unwrap()).await;
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn webhook_token_and_trigger() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let pid = process(&ctx, &ctx.org_id, None).await;
    let flow = create_flow(&ctx, &editor, &pid).await;
    let id = flow["id"].as_str().unwrap().to_string();
    let uri = format!("/api/webhooks/flows/{id}");

    // sin token configurado → 404 incluso con algo en la cabecera
    let (s, _) = webhook(&ctx, &uri, Some("loquesea"), "{}").await;
    assert_eq!(s, 404);

    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/webhook-token"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/webhook-token"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 201, "{v}");
    let token = v["token"].as_str().unwrap().to_string();
    assert!(token.len() >= 43);
    assert_eq!(
        v["url"],
        format!("http://localhost:3000/api/webhooks/flows/{id}")
    );
    assert_eq!(v["header"], "X-Kimeku-Webhook-Token");
    // en BD solo el hash
    let stored: Vec<u8> =
        sqlx::query_scalar("SELECT webhook_token_hash FROM flow_definitions WHERE id = $1")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(
        stored,
        kimeku_core::crypto::sha256(token.as_bytes()).to_vec()
    );
    let (_, f) = ctx
        .request("GET", &format!("/api/flows/{id}"), Some(&viewer), None)
        .await;
    assert_eq!(f["hasWebhook"], true);
    assert!(!f.to_string().contains(&token));

    // sin token, token incorrecto, flow inexistente: mismo 404
    let (s1, b1) = webhook(&ctx, &uri, None, "{}").await;
    let (s2, b2) = webhook(&ctx, &uri, Some("kmkwh_incorrecto"), "{}").await;
    let (s3, b3) = webhook(&ctx, "/api/webhooks/flows/no-existe", Some(&token), "{}").await;
    assert_eq!(
        (s1, s2, s3),
        (
            StatusCode::NOT_FOUND,
            StatusCode::NOT_FOUND,
            StatusCode::NOT_FOUND
        )
    );
    assert_eq!(b1, b2);
    assert_eq!(b2, b3);
    // token en query string: rechazado aunque sea correcto
    let (s, _) = webhook(&ctx, &format!("{uri}?token={token}"), None, "{}").await;
    assert_eq!(s, 400);
    let (s, _) = webhook(&ctx, &format!("{uri}?token={token}"), Some(&token), "{}").await;
    assert_eq!(s, 400);
    // JSON no válido
    let (s, _) = webhook(&ctx, &uri, Some(&token), "{no json").await;
    assert_eq!(s, 400);
    // cuerpo > 1 MiB
    let big = format!("{{\"x\":\"{}\"}}", "a".repeat(1024 * 1024 + 10));
    let (s, _) = webhook(&ctx, &uri, Some(&token), &big).await;
    assert_eq!(s, 413);

    // correcto
    let (s, v) = webhook(&ctx, &uri, Some(&token), r#"{"amount": 42}"#).await;
    assert_eq!(s, 202, "{v}");
    let exec_id = v["executionId"].as_str().unwrap().to_string();
    let (status, triggered_by, version, input): (String, String, i32, Value) = sqlx::query_as(
        "SELECT status, triggered_by, flow_version, input FROM flow_executions WHERE id = $1",
    )
    .bind(&exec_id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(
        (status.as_str(), triggered_by.as_str(), version),
        ("PENDING", "webhook", 1)
    );
    assert_eq!(input, json!({"amount": 42}));
    // la versión disparada queda en flow_versions
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM flow_versions WHERE flow_id = $1 AND version = 1")
            .bind(&id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(n, 1);
    // cuerpo vacío → input null
    let (s, _) = webhook(&ctx, &uri, Some(&token), "").await;
    assert_eq!(s, 202);

    // la ejecución es visible por la API
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/flow-executions/{exec_id}"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["triggeredBy"], "webhook");
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/flows/{id}/executions"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["items"].as_array().unwrap().len(), 2);

    // desactivado → 404
    ctx.request(
        "POST",
        &format!("/api/flows/{id}/deactivate"),
        Some(&editor),
        None,
    )
    .await;
    let (s, _) = webhook(&ctx, &uri, Some(&token), "{}").await;
    assert_eq!(s, 404);
    ctx.request(
        "POST",
        &format!("/api/flows/{id}/activate"),
        Some(&editor),
        None,
    )
    .await;

    // rotar: el token viejo deja de servir
    let (_, v) = ctx
        .request(
            "POST",
            &format!("/api/flows/{id}/webhook-token"),
            Some(&editor),
            None,
        )
        .await;
    let new_token = v["token"].as_str().unwrap().to_string();
    let (s, _) = webhook(&ctx, &uri, Some(&token), "{}").await;
    assert_eq!(s, 404);
    let (s, _) = webhook(&ctx, &uri, Some(&new_token), "{}").await;
    assert_eq!(s, 202);
    // revocar
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/flows/{id}/webhook-token"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 204);
    let (s, _) = webhook(&ctx, &uri, Some(&new_token), "{}").await;
    assert_eq!(s, 404);

    let actions: Vec<String> = sqlx::query_scalar(
        "SELECT action FROM activity_log WHERE entity_type = 'flow' AND entity_id = $1 AND action LIKE 'webhook%' ORDER BY id",
    )
    .bind(&id)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(
        actions,
        [
            "webhook_token_created",
            "webhook_token_rotated",
            "webhook_token_revoked"
        ]
    );
    // ninguna entrada de la línea de tiempo contiene el token
    let leaked: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE after::text LIKE $1 OR before::text LIKE $1",
    )
    .bind(format!("%{}%", &token[6..20]))
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(leaked, 0);
}

#[tokio::test]
async fn openapi_documents_flow_routes() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let (s, v) = ctx.request("GET", "/api/openapi.json", None, None).await;
    assert_eq!(s, 200);
    for p in [
        "/api/flows",
        "/api/flows/{id}",
        "/api/flows/{id}/versions",
        "/api/flows/{id}/diff",
        "/api/flows/{id}/webhook-token",
        "/api/flows/{id}/run",
        "/api/flow-executions/{id}",
        "/api/flow-executions/{id}/nodes/{node_id}/complete",
        "/api/webhooks/flows/{id}",
    ] {
        assert!(v["paths"][p].is_object(), "falta {p}");
    }
}
