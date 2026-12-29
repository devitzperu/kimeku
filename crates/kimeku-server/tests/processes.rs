//! Tests de integración de procesos: visibilidad, edición con versiones, diff,
//! restauración, jerarquía/orden trazados, borrado, líneas de tiempo y auditoría.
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

/// Usuario de otra organización (con su sesión).
async fn other_org_user(ctx: &TestCtx, role: &str) -> TestUser {
    let org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', $1) RETURNING id",
    )
    .bind(format!("otra-{}", kimeku_core::ids::new_id()))
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, role) VALUES ($1, 'Ajeno', $2, $3) RETURNING id",
    )
    .bind(&org)
    .bind(format!("{}@otra.local", kimeku_core::ids::new_id()))
    .bind(role)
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

async fn area(ctx: &TestCtx, name: &str, members: &[&TestUser]) -> String {
    let id: String =
        sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, $2) RETURNING id")
            .bind(&ctx.org_id)
            .bind(name)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    for m in members {
        sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
            .bind(&id)
            .bind(&m.id)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    id
}

async fn create(ctx: &TestCtx, u: &TestUser, body: Value) -> String {
    let (s, v) = ctx
        .request("POST", "/api/processes", Some(u), Some(body))
        .await;
    assert_eq!(s, 201, "{v}");
    v["id"].as_str().unwrap().to_owned()
}

async fn activity_actions(ctx: &TestCtx, entity_type: &str, entity_id: &str) -> Vec<String> {
    sqlx::query_scalar(
        "SELECT action FROM activity_log WHERE entity_type = $1 AND entity_id = $2 ORDER BY id",
    )
    .bind(entity_type)
    .bind(entity_id)
    .fetch_all(&ctx.state.pool)
    .await
    .unwrap()
}

fn ids(list: &Value) -> Vec<String> {
    list["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn anonymous_gets_401() {
    let Some(ctx) = ctx().await else { return };
    for (m, uri) in [
        ("GET", "/api/processes"),
        ("POST", "/api/processes"),
        ("GET", "/api/processes/x"),
        ("POST", "/api/processes/reorder"),
        ("GET", "/api/activity"),
    ] {
        let (s, _) = ctx.request(m, uri, None, Some(json!({}))).await;
        assert_eq!(s, 401, "{m} {uri}");
    }
}

#[tokio::test]
async fn create_list_detail_and_roles() {
    let Some(ctx) = ctx().await else { return };
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let tag: String =
        sqlx::query_scalar("INSERT INTO tags (org_id, name) VALUES ($1, 'urgente') RETURNING id")
            .bind(&ctx.org_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();

    let root = create(
        &ctx,
        &editor,
        json!({
            "title": "Onboarding",
            "description": "# Pasos\nuno",
            "tagIds": [tag],
            "steps": [
                {"id": "s1", "title": "Firmar contrato", "kind": "approval", "inputs": ["contrato"], "doneCriteria": "firmado"},
                {"id": "s2", "title": "Crear cuentas", "kind": "manual", "responsibleUserId": editor.id}
            ],
            "codeBlocks": [{"language": "bash", "path": "scripts/alta.sh", "code": "echo hola"}]
        }),
    )
    .await;
    let c1 = create(&ctx, &editor, json!({"title": "Hijo 1", "parentId": root})).await;
    let c2 = create(&ctx, &editor, json!({"title": "Hijo 2", "parentId": root})).await;

    // Viewer lee pero no crea.
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes",
            Some(&viewer),
            Some(json!({"title": "x"})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, list) = ctx
        .request("GET", "/api/processes", Some(&viewer), None)
        .await;
    assert_eq!(s, 200, "{list}");
    assert_eq!(ids(&list).len(), 3);
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == c2.as_str())
        .unwrap();
    assert_eq!(item["parentId"], root.as_str());
    assert_eq!(item["position"], 1);
    assert_eq!(item["version"], 1);

    // Filtro por título (sin tildes ni mayúsculas).
    let (_, list) = ctx
        .request("GET", "/api/processes?q=ONBOÁRDING", Some(&viewer), None)
        .await;
    assert_eq!(ids(&list), vec![root.clone()]);

    let (s, d) = ctx
        .request("GET", &format!("/api/processes/{c1}"), Some(&viewer), None)
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["breadcrumbs"][0]["id"], root.as_str());
    assert_eq!(d["canEdit"], false);

    let (_, d) = ctx
        .request(
            "GET",
            &format!("/api/processes/{root}"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(d["steps"][0]["kind"], "approval");
    assert_eq!(d["tags"][0]["name"], "urgente");
    assert_eq!(d["codeBlocks"][0]["path"], "scripts/alta.sh");
    assert_eq!(d["children"].as_array().unwrap().len(), 2);
    assert_eq!(d["canEdit"], true);

    assert_eq!(
        activity_actions(&ctx, "process", &root).await,
        vec!["created"]
    );

    // Padre inexistente → 404; id desconocido → 404.
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes",
            Some(&editor),
            Some(json!({"title": "x", "parentId": "nope"})),
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request("GET", "/api/processes/nope", Some(&viewer), None)
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn validation_errors_are_400() {
    let Some(ctx) = ctx().await else { return };
    let editor = ctx.user("EDITOR", None).await;
    let cases = [
        json!({"title": ""}),
        json!({"title": "x".repeat(201)}),
        json!({"title": "x", "steps": [{"id": "a", "title": "t", "kind": "magic"}]}),
        json!({"title": "x", "steps": [{"id": "a", "title": "t", "kind": "manual", "extra": 1}]}),
        json!({"title": "x", "steps": [{"id": "a", "title": "t", "kind": "manual"}, {"id": "a", "title": "t", "kind": "note"}]}),
        json!({"title": "x", "steps": (0..201).map(|i| json!({"id": i.to_string(), "title": "t", "kind": "manual"})).collect::<Vec<_>>()}),
        json!({"title": "x", "steps": [{"id": "a", "title": "t", "kind": "manual", "description": "d".repeat(20_001)}]}),
        json!({"title": "x", "steps": [{"id": "a", "title": "t", "kind": "manual", "responsibleUserId": "nadie"}]}),
        json!({"title": "x", "areaIds": ["no-existe"]}),
        json!({"title": "x", "codeBlocks": [{"language": "sh", "path": "../etc/passwd", "code": ""}]}),
        json!({"title": "x", "fileIds": ["no-existe"]}),
        json!({"title": "x", "desconocido": true}),
    ];
    for body in cases {
        let (s, v) = ctx
            .request("POST", "/api/processes", Some(&editor), Some(body.clone()))
            .await;
        assert_eq!(s, 400, "{body} → {v}");
    }
}

#[tokio::test]
async fn other_org_gets_404() {
    let Some(ctx) = ctx().await else { return };
    let editor = ctx.user("EDITOR", None).await;
    let pid = create(&ctx, &editor, json!({"title": "Interno"})).await;
    let stranger = other_org_user(&ctx, "ADMIN").await;
    for (m, uri, body) in [
        ("GET", format!("/api/processes/{pid}"), None),
        (
            "PUT",
            format!("/api/processes/{pid}"),
            Some(json!({"title": "hack"})),
        ),
        ("DELETE", format!("/api/processes/{pid}"), None),
        (
            "POST",
            format!("/api/processes/{pid}/move"),
            Some(json!({"parentId": null})),
        ),
        ("GET", format!("/api/processes/{pid}/versions"), None),
        ("GET", format!("/api/processes/{pid}/activity"), None),
    ] {
        let (s, v) = ctx.request(m, &uri, Some(&stranger), body).await;
        assert_eq!(s, 404, "{m} {uri} {v}");
    }
    let (_, list) = ctx
        .request("GET", "/api/processes", Some(&stranger), None)
        .await;
    assert!(ids(&list).is_empty());
    // Tampoco puede colgar un proceso de uno ajeno.
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes",
            Some(&stranger),
            Some(json!({"title": "x", "parentId": pid})),
        )
        .await;
    assert_eq!(s, 404);
    // Ni ver la actividad ajena.
    let (_, page) = ctx
        .request("GET", "/api/activity", Some(&stranger), None)
        .await;
    assert!(page["items"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn client_sees_only_shared_and_never_writes() {
    let Some(ctx) = ctx().await else { return };
    let editor = ctx.user("EDITOR", None).await;
    let c1 = ctx.client("Cliente 1").await;
    let c2 = ctx.client("Cliente 2").await;
    let client_user = ctx.user("CLIENT", Some(&c1)).await;
    let shared = create(
        &ctx,
        &editor,
        json!({"title": "Compartido", "clientIds": [c1, c2], "codeBlocks": [{"language": "sql", "code": "select 1"}]}),
    )
    .await;
    let private = create(
        &ctx,
        &editor,
        json!({"title": "Privado", "clientIds": [c2]}),
    )
    .await;
    let internal = create(&ctx, &editor, json!({"title": "Interno"})).await;

    let (s, list) = ctx
        .request("GET", "/api/processes", Some(&client_user), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(ids(&list), vec![shared.clone()]);
    assert_eq!(list["items"][0]["clientIds"], json!([c1]));

    let (s, d) = ctx
        .request(
            "GET",
            &format!("/api/processes/{shared}"),
            Some(&client_user),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(d["clients"].as_array().unwrap().len(), 1);
    assert!(d["codeBlocks"].as_array().unwrap().is_empty());
    assert_eq!(d["canEdit"], false);
    for pid in [&private, &internal] {
        let (s, _) = ctx
            .request(
                "GET",
                &format!("/api/processes/{pid}"),
                Some(&client_user),
                None,
            )
            .await;
        assert_eq!(s, 404);
    }
    // Nunca escribe.
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{shared}"),
            Some(&client_user),
            Some(json!({"title": "x"})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes",
            Some(&client_user),
            Some(json!({"title": "x"})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/processes/{shared}/move"),
            Some(&client_user),
            Some(json!({"parentId": null})),
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/processes/{shared}"),
            Some(&client_user),
            None,
        )
        .await;
    assert_eq!(s, 403);
    // Versiones y línea de tiempo son internas.
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/processes/{shared}/versions"),
            Some(&client_user),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/processes/{shared}/activity"),
            Some(&client_user),
            None,
        )
        .await;
    assert_eq!(s, 403);
}

#[tokio::test]
async fn areas_restrict_visibility_and_editing() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let member = ctx.user("EDITOR", None).await;
    let outsider = ctx.user("EDITOR", None).await;
    let a = area(&ctx, "Finanzas", &[&member]).await;
    let pid = create(
        &ctx,
        &admin,
        json!({"title": "Cierre mensual", "areaIds": [a]}),
    )
    .await;

    let (_, list) = ctx
        .request("GET", "/api/processes", Some(&outsider), None)
        .await;
    assert!(!ids(&list).contains(&pid));
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/processes/{pid}"),
            Some(&outsider),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&outsider),
            Some(json!({"title": "x"})),
        )
        .await;
    assert_eq!(s, 404);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes",
            Some(&outsider),
            Some(json!({"title": "x", "parentId": pid})),
        )
        .await;
    assert_eq!(s, 404);

    let (_, list) = ctx
        .request("GET", "/api/processes", Some(&member), None)
        .await;
    assert!(ids(&list).contains(&pid));
    let (s, v) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&member),
            Some(json!({"title": "Cierre mensual v2"})),
        )
        .await;
    assert_eq!(s, 200, "{v}");

    // Un hijo visible de un padre no visible aparece sin parentId.
    let child = create(
        &ctx,
        &admin,
        json!({"title": "Hijo abierto", "parentId": pid}),
    )
    .await;
    let (_, list) = ctx
        .request("GET", "/api/processes", Some(&outsider), None)
        .await;
    let item = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"] == child.as_str())
        .unwrap()
        .clone();
    assert_eq!(item["parentId"], Value::Null);
    let (_, d) = ctx
        .request(
            "GET",
            &format!("/api/processes/{child}"),
            Some(&outsider),
            None,
        )
        .await;
    assert_eq!(d["parentId"], Value::Null);
    assert!(d["breadcrumbs"].as_array().unwrap().is_empty());
}

#[tokio::test]
async fn update_versions_diff_and_restore() {
    let Some(ctx) = ctx().await else { return };
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let pid = create(
        &ctx,
        &editor,
        json!({
            "title": "Facturación",
            "description": "uno\ndos\ntres",
            "codeBlocks": [{"language": "sql", "code": "select 1"}]
        }),
    )
    .await;
    let (_, d) = ctx
        .request("GET", &format!("/api/processes/{pid}"), Some(&editor), None)
        .await;
    let block_id = d["codeBlocks"][0]["id"].as_str().unwrap().to_owned();

    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&viewer),
            Some(json!({"title": "x"})),
        )
        .await;
    assert_eq!(s, 403);

    // v1 → v2
    let (s, d) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&editor),
            Some(json!({
                "description": "uno\nDOS\ntres",
                "steps": [{"id": "a", "title": "Emitir", "kind": "automated"}],
                "codeBlocks": [
                    {"id": block_id, "language": "sql", "code": "select 2"},
                    {"language": "python", "path": "src/x.py", "code": "print(1)"}
                ],
                "note": "corrige paso 2",
                "expectedVersion": 1
            })),
        )
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["version"], 2);
    assert_eq!(d["codeBlocks"].as_array().unwrap().len(), 2);
    assert_eq!(d["codeBlocks"][0]["id"], block_id.as_str());

    // Versión desactualizada → 409.
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&editor),
            Some(json!({"title": "otro", "expectedVersion": 1})),
        )
        .await;
    assert_eq!(s, 409);

    // Sin cambios → sin versión nueva.
    let (s, d) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&editor),
            Some(json!({"description": "uno\nDOS\ntres"})),
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(d["version"], 2);

    // v2 → v3 (quita un bloque, cambia el título)
    let (s, d) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&editor),
            Some(json!({"title": "Facturación mensual", "codeBlocks": [{"id": block_id, "language": "sql", "code": "select 3"}]})),
        )
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["version"], 3);

    let (s, vl) = ctx
        .request(
            "GET",
            &format!("/api/processes/{pid}/versions"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200, "{vl}");
    assert_eq!(vl["currentVersion"], 3);
    let versions: Vec<i64> = vl["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["version"].as_i64().unwrap())
        .collect();
    assert_eq!(versions, vec![2, 1]);
    assert_eq!(vl["items"][1]["note"], "corrige paso 2");

    let (s, v1) = ctx
        .request(
            "GET",
            &format!("/api/processes/{pid}/versions/1"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v1["data"]["description"], "uno\ndos\ntres");
    assert_eq!(v1["current"], false);
    let (_, v3) = ctx
        .request(
            "GET",
            &format!("/api/processes/{pid}/versions/3"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(v3["current"], true);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/processes/{pid}/versions/99"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 404);

    let (s, diff) = ctx
        .request(
            "GET",
            &format!("/api/processes/{pid}/versions/1/diff/2"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200, "{diff}");
    let changes = diff["changes"].as_array().unwrap();
    let fields: Vec<&str> = changes
        .iter()
        .map(|c| c["field"].as_str().unwrap())
        .collect();
    assert!(fields.contains(&"description"), "{fields:?}");
    assert!(fields.contains(&"steps"));
    assert!(fields.contains(&"codeBlocks"));
    assert!(!fields.contains(&"title"));
    let desc = changes
        .iter()
        .find(|c| c["field"] == "description")
        .unwrap();
    let lines = desc["lines"].as_array().unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l["tag"] == "delete" && l["value"] == "dos")
    );
    assert!(
        lines
            .iter()
            .any(|l| l["tag"] == "insert" && l["value"] == "DOS")
    );

    // Restaurar v1 → v4 con el contenido de v1.
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/processes/{pid}/versions/1/restore"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/processes/{pid}/versions/3/restore"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 400);
    let (s, d) = ctx
        .request(
            "POST",
            &format!("/api/processes/{pid}/versions/1/restore"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["version"], 4);
    assert_eq!(d["title"], "Facturación");
    assert_eq!(d["description"], "uno\ndos\ntres");
    assert!(d["steps"].as_array().unwrap().is_empty());
    assert_eq!(d["codeBlocks"][0]["code"], "select 1");

    assert_eq!(
        activity_actions(&ctx, "process", &pid).await,
        vec!["created", "updated", "updated", "restored"]
    );
    let (b, a): (Value, Value) = sqlx::query_as(
        "SELECT before, after FROM activity_log WHERE entity_id = $1 AND action = 'updated' ORDER BY id LIMIT 1",
    )
    .bind(&pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(b["description"], "uno\ndos\ntres");
    assert_eq!(a["description"], "uno\nDOS\ntres");
    assert_eq!(b["version"], 1);
    assert_eq!(a["version"], 2);
    assert!(b.get("title").is_none());
    let reason: Option<String> = sqlx::query_scalar(
        "SELECT reason FROM activity_log WHERE entity_id = $1 AND action = 'updated' ORDER BY id LIMIT 1",
    )
    .bind(&pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(reason.as_deref(), Some("corrige paso 2"));
}

#[tokio::test]
async fn move_and_reorder_are_traced_and_cycles_rejected() {
    let Some(ctx) = ctx().await else { return };
    let editor = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let a = create(&ctx, &editor, json!({"title": "A"})).await;
    let b = create(&ctx, &editor, json!({"title": "B", "parentId": a})).await;
    let c = create(&ctx, &editor, json!({"title": "C", "parentId": b})).await;
    let d = create(&ctx, &editor, json!({"title": "D"})).await;

    // Ciclos: A bajo C (descendiente) y A bajo sí mismo.
    for parent in [&c, &a] {
        let (s, v) = ctx
            .request(
                "POST",
                &format!("/api/processes/{a}/move"),
                Some(&editor),
                Some(json!({"parentId": parent})),
            )
            .await;
        assert_eq!(s, 400, "{v}");
        assert!(
            v["error"]["message"].as_str().unwrap().contains("ciclo"),
            "{v}"
        );
    }
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/processes/{a}/move"),
            Some(&viewer),
            Some(json!({"parentId": d})),
        )
        .await;
    assert_eq!(s, 403);

    // C pasa a la raíz en la posición 0.
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/processes/{c}/move"),
            Some(&editor),
            Some(json!({"parentId": null, "position": 0})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["position"], 0);
    let (_, list) = ctx
        .request("GET", "/api/processes", Some(&editor), None)
        .await;
    let roots: Vec<String> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["parentId"].is_null())
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(roots, vec![c.clone(), a.clone(), d.clone()]);
    let (bef, aft): (Value, Value) = sqlx::query_as(
        "SELECT before, after FROM activity_log WHERE entity_id = $1 AND action = 'moved'",
    )
    .bind(&c)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(bef["parentId"], b.as_str());
    assert_eq!(aft["parentId"], Value::Null);
    assert_eq!(aft["position"], 0);

    // Reordenar la raíz: D, C, A.
    let (s, v) = ctx
        .request(
            "POST",
            "/api/processes/reorder",
            Some(&editor),
            Some(json!({"parentId": null, "orderedIds": [d, c, a]})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let (_, list) = ctx
        .request("GET", "/api/processes", Some(&editor), None)
        .await;
    let roots: Vec<String> = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["parentId"].is_null())
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(roots, vec![d.clone(), c.clone(), a.clone()]);
    let (bef, aft): (Value, Value) = sqlx::query_as(
        "SELECT before, after FROM activity_log WHERE entity_type = 'process_root' AND action = 'reordered'",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(bef["order"], json!([c, a, d]));
    assert_eq!(aft["order"], json!([d, c, a]));
    assert!(
        activity_actions(&ctx, "process", &d)
            .await
            .contains(&"reordered".to_owned())
    );

    // Ids que no son hijos de ese padre → 400; repetidos → 400; viewer → 403.
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes/reorder",
            Some(&editor),
            Some(json!({"parentId": a, "orderedIds": [d]})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes/reorder",
            Some(&editor),
            Some(json!({"parentId": null, "orderedIds": [d, d]})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request(
            "POST",
            "/api/processes/reorder",
            Some(&viewer),
            Some(json!({"parentId": null, "orderedIds": [a, d]})),
        )
        .await;
    assert_eq!(s, 403);

    // Línea de tiempo de A con descendientes (B) y paginación.
    let (s, page) = ctx
        .request(
            "GET",
            &format!("/api/processes/{a}/activity?includeChildren=true&limit=1"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 200, "{page}");
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    let cursor = page["nextCursor"].as_i64().unwrap();
    let (_, page2) = ctx
        .request(
            "GET",
            &format!("/api/processes/{a}/activity?includeChildren=true&limit=50&cursor={cursor}"),
            Some(&viewer),
            None,
        )
        .await;
    let entities: Vec<&str> = page2["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["entityId"].as_str().unwrap())
        .collect();
    assert!(entities.contains(&b.as_str()), "{page2}");
    let (_, only_a) = ctx
        .request(
            "GET",
            &format!("/api/processes/{a}/activity"),
            Some(&viewer),
            None,
        )
        .await;
    assert!(
        only_a["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["entityId"] == a.as_str())
    );
}

#[tokio::test]
async fn delete_is_admin_only_and_traced() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let root = create(
        &ctx,
        &editor,
        json!({"title": "Raíz", "description": "texto"}),
    )
    .await;
    let child = create(&ctx, &editor, json!({"title": "Hijo", "parentId": root})).await;
    let sibling = create(&ctx, &editor, json!({"title": "Hermano"})).await;

    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/processes/{root}"),
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, _) = ctx
        .request(
            "DELETE",
            &format!("/api/processes/{root}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 204);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/processes/{child}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 404);
    let before: Value = sqlx::query_scalar(
        "SELECT before FROM activity_log WHERE entity_id = $1 AND action = 'deleted'",
    )
    .bind(&root)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(before["title"], "Raíz");
    assert_eq!(before["description"], "texto");
    assert_eq!(
        activity_actions(&ctx, "process", &child).await,
        vec!["created", "deleted"]
    );
    // El hermano se compacta a la posición 0.
    let (_, d) = ctx
        .request(
            "GET",
            &format!("/api/processes/{sibling}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(d["position"], 0);
}

#[tokio::test]
async fn org_wide_activity_is_admin_only_with_filters() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let p1 = create(&ctx, &editor, json!({"title": "Uno"})).await;
    let _p2 = create(&ctx, &admin, json!({"title": "Dos"})).await;

    let (s, _) = ctx
        .request("GET", "/api/activity", Some(&editor), None)
        .await;
    assert_eq!(s, 403);
    let (s, page) = ctx
        .request("GET", "/api/activity", Some(&admin), None)
        .await;
    assert_eq!(s, 200, "{page}");
    assert_eq!(page["items"].as_array().unwrap().len(), 2);
    assert_eq!(page["items"][0]["actorKind"], "user");

    let (_, page) = ctx
        .request(
            "GET",
            &format!("/api/activity?entityType=process&entityId={p1}"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["actorId"], editor.id.as_str());
    assert_eq!(page["items"][0]["actorName"], "Usuario EDITOR");

    let (_, page) = ctx
        .request(
            "GET",
            &format!("/api/activity?actorId={}", admin.id),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);

    let (_, page) = ctx
        .request(
            "GET",
            "/api/activity?from=2999-01-01T00:00:00Z",
            Some(&admin),
            None,
        )
        .await;
    assert!(page["items"].as_array().unwrap().is_empty());
    let (_, page) = ctx
        .request(
            "GET",
            "/api/activity?to=2999-01-01T00:00:00Z&limit=1",
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert!(page["nextCursor"].is_i64());
    let (s, _) = ctx
        .request("GET", "/api/activity?from=ayer", Some(&admin), None)
        .await;
    assert_eq!(s, 400);
}

#[tokio::test]
async fn attachments_attach_and_detach_on_update() {
    let Some(ctx) = ctx().await else { return };
    let editor = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;
    let pid = create(&ctx, &editor, json!({"title": "Con adjuntos"})).await;
    let mut files = Vec::new();
    for (i, owner) in [&editor, &other].iter().enumerate() {
        let f: String = sqlx::query_scalar(
            "INSERT INTO files (org_id, uploaded_by, storage_key, original_name, mime_type, size_bytes, sha256)
             VALUES ($1, $2, $3, 'a.pdf', 'application/pdf', 10, '\\x00') RETURNING id",
        )
        .bind(&ctx.org_id)
        .bind(&owner.id)
        .bind(format!("k/{i}/{}", kimeku_core::ids::new_id()))
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
        files.push(f);
    }
    // Archivo de otra persona → 400.
    let (s, _) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&editor),
            Some(json!({"attachFileIds": [files[1]]})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, d) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&editor),
            Some(json!({"attachFileIds": [files[0]]})),
        )
        .await;
    assert_eq!(s, 200, "{d}");
    assert_eq!(d["attachments"][0]["fileId"], files[0].as_str());
    assert_eq!(d["version"], 2);
    let (s, d) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{pid}"),
            Some(&editor),
            Some(json!({"detachFileIds": [files[0]]})),
        )
        .await;
    assert_eq!(s, 200);
    assert!(d["attachments"].as_array().unwrap().is_empty());
    assert_eq!(d["version"], 3);
}

#[tokio::test]
async fn openapi_documents_process_routes() {
    let Some(ctx) = ctx().await else { return };
    let (_, v) = ctx.request("GET", "/api/openapi.json", None, None).await;
    for path in [
        "/api/processes",
        "/api/processes/{id}",
        "/api/processes/{id}/move",
        "/api/processes/reorder",
        "/api/processes/{id}/versions/{a}/diff/{b}",
        "/api/processes/{id}/versions/{v}/restore",
        "/api/processes/{id}/activity",
        "/api/activity",
        "/api/areas/{id}/members/{user_id}",
        "/api/org-nodes/{id}/move",
        "/api/tags/{id}",
        "/api/clients/{id}/users",
    ] {
        assert!(v["paths"][path].is_object(), "falta {path}");
    }
}

#[tokio::test]
async fn client_detail_hides_internal_step_fields_and_tags() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let c = ctx.client("Cliente").await;
    let cu = ctx.user("CLIENT", Some(&c)).await;
    let tag: String =
        sqlx::query_scalar("INSERT INTO tags (org_id, name) VALUES ($1, 'interna') RETURNING id")
            .bind(&ctx.org_id)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    let id = create(
        &ctx,
        &admin,
        json!({
            "title": "Compartido",
            "clientIds": [c],
            "tagIds": [tag],
            "steps": [{"id": "s1", "title": "Paso", "kind": "manual",
                       "responsibleRole": "Contabilidad", "responsibleUserId": editor.id}]
        }),
    )
    .await;
    let (s, v) = ctx
        .request("GET", &format!("/api/processes/{id}"), Some(&cu), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["tags"], json!([]));
    assert_eq!(v["steps"][0]["title"], "Paso");
    assert!(v["steps"][0].get("responsibleUserId").is_none(), "{v}");
    assert!(v["steps"][0].get("responsibleRole").is_none(), "{v}");
    assert!(!v.to_string().contains(&editor.id));
    assert!(!v.to_string().contains("Contabilidad"));
    let (_, list) = ctx.request("GET", "/api/processes", Some(&cu), None).await;
    assert_eq!(list["truncated"], false);
    assert_eq!(list["items"][0]["tagIds"], json!([]));
    // Los internos siguen viéndolo todo.
    let (_, v) = ctx
        .request("GET", &format!("/api/processes/{id}"), Some(&editor), None)
        .await;
    assert_eq!(v["steps"][0]["responsibleUserId"], editor.id.as_str());
    assert_eq!(v["tags"][0]["id"], tag.as_str());
}

#[tokio::test]
async fn old_versions_require_visibility_under_their_own_areas() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let member = ctx.user("EDITOR", None).await;
    let secret_area = area(&ctx, "Gerencia", &[]).await;
    let open_area = area(&ctx, "Operaciones", &[&member]).await;
    // v1: restringido a Gerencia (member no lo ve) con contenido sensible.
    let id = create(
        &ctx,
        &admin,
        json!({"title": "Plan", "description": "salarios secretos", "areaIds": [secret_area]}),
    )
    .await;
    let (s, _) = ctx
        .request("GET", &format!("/api/processes/{id}"), Some(&member), None)
        .await;
    assert_eq!(s, 404);
    // v2: se abre a Operaciones y se limpia el contenido.
    let (s, v) = ctx
        .request(
            "PUT",
            &format!("/api/processes/{id}"),
            Some(&admin),
            Some(json!({"description": "público", "areaIds": [open_area], "note": "nota interna"})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["version"], 2);

    // member ve la versión vigente, pero no la anterior (tenía otras áreas).
    let (s, _) = ctx
        .request("GET", &format!("/api/processes/{id}"), Some(&member), None)
        .await;
    assert_eq!(s, 200);
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/processes/{id}/versions"),
            Some(&member),
            None,
        )
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["currentVersion"], 2);
    assert_eq!(v["items"], json!([]), "{v}");
    for path in [
        format!("/api/processes/{id}/versions/1"),
        format!("/api/processes/{id}/versions/1/diff/2"),
        format!("/api/processes/{id}/versions/2/diff/1"),
    ] {
        let (s, v) = ctx.request("GET", &path, Some(&member), None).await;
        assert_eq!(s, 404, "{path} -> {v}");
    }
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/processes/{id}/versions/2"),
            Some(&member),
            None,
        )
        .await;
    assert_eq!(s, 200);
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/processes/{id}/versions/1/restore"),
            Some(&member),
            None,
        )
        .await;
    assert_eq!(s, 404, "{v}");
    // La línea de tiempo no muestra los datos de entonces.
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/processes/{id}/activity"),
            Some(&member),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert!(!v["items"].as_array().unwrap().is_empty());
    assert!(!v.to_string().contains("salarios secretos"), "{v}");
    assert!(!v.to_string().contains(&secret_area), "{v}");

    // ADMIN lo ve todo.
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/processes/{id}/versions/1"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["data"]["description"], "salarios secretos");
    let (_, v) = ctx
        .request(
            "GET",
            &format!("/api/processes/{id}/activity"),
            Some(&admin),
            None,
        )
        .await;
    assert!(v.to_string().contains("salarios secretos"));
}

#[tokio::test]
async fn unauthorized_process_writes_do_not_wait_for_row_locks() {
    let Some(ctx) = ctx().await else { return };
    let admin = ctx.user("ADMIN", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let editor = ctx.user("EDITOR", None).await;
    let id = create(&ctx, &admin, json!({"title": "Bloqueado"})).await;
    ctx.request(
        "PUT",
        &format!("/api/processes/{id}"),
        Some(&admin),
        Some(json!({"title": "Bloqueado v2"})),
    )
    .await;
    let mut hold = ctx.state.pool.begin().await.unwrap();
    sqlx::query("SELECT 1 FROM processes WHERE id = $1 FOR UPDATE")
        .bind(&id)
        .execute(&mut *hold)
        .await
        .unwrap();
    let wait = std::time::Duration::from_secs(3);
    for (u, method, path, body) in [
        (
            &viewer,
            "PUT",
            format!("/api/processes/{id}"),
            Some(json!({"title": "x"})),
        ),
        (
            &viewer,
            "POST",
            format!("/api/processes/{id}/move"),
            Some(json!({"parentId": null})),
        ),
        (
            &viewer,
            "POST",
            format!("/api/processes/{id}/versions/1/restore"),
            None,
        ),
        (&editor, "DELETE", format!("/api/processes/{id}"), None),
    ] {
        let r = tokio::time::timeout(wait, ctx.request(method, &path, Some(u), body))
            .await
            .expect("no debe esperar al bloqueo");
        assert_eq!(r.0, 403, "{method} {path}");
    }
    hold.rollback().await.unwrap();
}
