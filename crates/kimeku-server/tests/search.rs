//! Búsqueda global: autorización en SQL (áreas, organización, cliente), errores de tipeo,
//! acentos y fragmentos seguros. Requiere KIMEKU_TEST_DATABASE_URL.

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

async fn process(
    ctx: &TestCtx,
    org: &str,
    title: &str,
    desc: &str,
    area: Option<&str>,
    created_by: Option<&str>,
) -> String {
    let id: String = sqlx::query_scalar(
        "INSERT INTO processes (org_id, title, description, created_by) VALUES ($1, $2, $3, $4) RETURNING id",
    )
    .bind(org)
    .bind(title)
    .bind(desc)
    .bind(created_by)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    if let Some(a) = area {
        sqlx::query("INSERT INTO process_areas VALUES ($1, $2)")
            .bind(&id)
            .bind(a)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    id
}

async fn area(ctx: &TestCtx, name: &str, members: &[&str]) -> String {
    let id: String =
        sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, $2) RETURNING id")
            .bind(&ctx.org_id)
            .bind(name)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    for m in members {
        sqlx::query("INSERT INTO area_members VALUES ($1, $2)")
            .bind(&id)
            .bind(m)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    id
}

async fn bitacora(ctx: &TestCtx, title: &str, processes: &[&str]) -> String {
    let id: String =
        sqlx::query_scalar("INSERT INTO bitacoras (org_id, title) VALUES ($1, $2) RETURNING id")
            .bind(&ctx.org_id)
            .bind(title)
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    for p in processes {
        sqlx::query("INSERT INTO bitacora_processes VALUES ($1, $2)")
            .bind(&id)
            .bind(p)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    id
}

async fn search(ctx: &TestCtx, u: &TestUser, q: &str) -> Vec<Value> {
    let uri = format!("/api/search?q={}", url_encode(q));
    let (s, v) = ctx.request("GET", &uri, Some(u), None).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["results"].as_array().unwrap().clone()
}

fn url_encode(s: &str) -> String {
    url::form_urlencoded::byte_serialize(s.as_bytes()).collect()
}

fn ids(results: &[Value], kind: &str) -> Vec<String> {
    results
        .iter()
        .filter(|r| r["type"] == kind)
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn input_validation() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("VIEWER", None).await;
    let (s, _) = ctx.request("GET", "/api/search?q=hola", None, None).await;
    assert_eq!(s, 401);
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/search?q={}", "a".repeat(201)),
            Some(&u),
            None,
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request("GET", "/api/search?q=hola&types=usuarios", Some(&u), None)
        .await;
    assert_eq!(s, 400);
    let (s, v) = ctx.request("GET", "/api/search?q=a", Some(&u), None).await;
    assert_eq!(s, 200);
    assert_eq!(v, json!({"results": []}));
    // Solo signos o palabras vacías: sin error.
    let (s, _) = ctx
        .request(
            "GET",
            &format!("/api/search?q={}", url_encode("\"\" -- de la")),
            Some(&u),
            None,
        )
        .await;
    assert_eq!(s, 200);
}

#[tokio::test]
async fn processes_respect_areas_and_orgs() {
    let Some(ctx) = ctx().await else { return };
    let member = ctx.user("VIEWER", None).await;
    let outsider = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let finance = area(&ctx, "Finanzas", &[&member.id]).await;
    let open = process(
        &ctx,
        &ctx.org_id,
        "Proceso de compras",
        "Cómo comprar insumos",
        None,
        None,
    )
    .await;
    let restricted = process(
        &ctx,
        &ctx.org_id,
        "Proceso de compras confidencial",
        "Solo finanzas",
        Some(&finance),
        None,
    )
    .await;
    let own_restricted = process(
        &ctx,
        &ctx.org_id,
        "Compras propias",
        "x",
        Some(&finance),
        Some(&outsider.id),
    )
    .await;
    let other_org: String =
        sqlx::query_scalar("INSERT INTO organizations (name, slug) VALUES ('O', 'o') RETURNING id")
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    let foreign = process(
        &ctx,
        &other_org,
        "Proceso de compras ajeno",
        "x",
        None,
        None,
    )
    .await;

    let r = ids(&search(&ctx, &outsider, "compras").await, "process");
    assert!(r.contains(&open) && r.contains(&own_restricted), "{r:?}");
    assert!(!r.contains(&restricted) && !r.contains(&foreign), "{r:?}");

    let r = ids(&search(&ctx, &member, "compras").await, "process");
    assert!(r.contains(&open) && r.contains(&restricted) && r.contains(&own_restricted));
    assert!(!r.contains(&foreign));

    let r = ids(&search(&ctx, &admin, "compras").await, "process");
    assert_eq!(
        r.len(),
        3,
        "admin ve todo lo de su organización, nada de otra"
    );
    assert!(!r.contains(&foreign));

    // Errores de tipeo (trigramas) y acentos.
    let r = ids(
        &search(&ctx, &outsider, "procezo de conpras").await,
        "process",
    );
    assert!(r.contains(&open), "{r:?}");
    assert!(!r.contains(&restricted));
    let r = search(&ctx, &outsider, "como comprar").await;
    assert!(ids(&r, "process").contains(&open));
}

#[tokio::test]
async fn snippet_is_safe_html() {
    let Some(ctx) = ctx().await else { return };
    let u = ctx.user("VIEWER", None).await;
    process(
        &ctx,
        &ctx.org_id,
        "Despliegue",
        "Ejecutar <script>alert(1)</script> el despliegue & \"verificar\" la gestión",
        None,
        None,
    )
    .await;
    let r = search(&ctx, &u, "despliegue gestion").await;
    let snippet = r[0]["snippet"].as_str().unwrap();
    assert!(!snippet.contains("<script"), "{snippet}");
    assert!(snippet.contains("<mark>"), "{snippet}");
    assert!(
        snippet.contains("&amp;") || snippet.contains("&quot;"),
        "{snippet}"
    );
    let without_marks = snippet.replace("<mark>", "").replace("</mark>", "");
    assert!(
        !without_marks.contains('<') && !without_marks.contains('>'),
        "{snippet}"
    );
    assert_eq!(
        r[0]["href"].as_str().unwrap(),
        format!("/procesos/{}", r[0]["id"].as_str().unwrap())
    );
}

#[tokio::test]
async fn bitacoras_todos_and_clients() {
    let Some(ctx) = ctx().await else { return };
    let boss = ctx.user("VIEWER", None).await;
    let worker = ctx.user("VIEWER", None).await;
    let stranger = ctx.user("VIEWER", None).await;
    let b_node: String = sqlx::query_scalar(
        "INSERT INTO org_nodes (org_id, name, user_id) VALUES ($1, 'b', $2) RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(&boss.id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO org_nodes (org_id, name, user_id, parent_id) VALUES ($1, 'w', $2, $3)",
    )
    .bind(&ctx.org_id)
    .bind(&worker.id)
    .bind(&b_node)
    .execute(&ctx.state.pool)
    .await
    .unwrap();
    let secret_area = area(&ctx, "RRHH", &[&boss.id]).await;
    let hidden_proc = process(&ctx, &ctx.org_id, "Nóminas", "x", Some(&secret_area), None).await;
    let open_proc = process(&ctx, &ctx.org_id, "General", "x", None, None).await;
    let b_open = bitacora(&ctx, "Incidente de servidor", &[&open_proc]).await;
    let b_hidden = bitacora(&ctx, "Incidente de nóminas", &[&open_proc, &hidden_proc]).await;
    let b_free = bitacora(&ctx, "Incidente suelto", &[]).await;

    let r = ids(&search(&ctx, &worker, "incidente").await, "bitacora");
    assert!(r.contains(&b_open) && r.contains(&b_free));
    assert!(
        !r.contains(&b_hidden),
        "una bitácora con un proceso no visible no aparece"
    );
    let r = ids(&search(&ctx, &boss, "incidente").await, "bitacora");
    assert_eq!(r.len(), 3);

    let (_, wt) = ctx
        .request(
            "POST",
            "/api/todos",
            Some(&worker),
            Some(json!({"title": "Revisar incidente"})),
        )
        .await;
    let (_, st) = ctx
        .request(
            "POST",
            "/api/todos",
            Some(&stranger),
            Some(json!({"title": "Revisar incidente ajeno"})),
        )
        .await;
    let worker_todo = wt["id"].as_str().unwrap().to_string();
    let stranger_todo = st["id"].as_str().unwrap().to_string();
    let r = ids(&search(&ctx, &boss, "revisar incidente").await, "todo");
    assert_eq!(r, vec![worker_todo.clone()], "propias o de subordinados");
    let r = ids(&search(&ctx, &worker, "revisar").await, "todo");
    assert_eq!(r, vec![worker_todo.clone()]);
    let r = ids(&search(&ctx, &stranger, "revisar").await, "todo");
    assert_eq!(r, vec![stranger_todo]);

    let client = ctx.client("Industrias Pérez").await;
    let r = search(&ctx, &worker, "industrias perez").await;
    assert_eq!(ids(&r, "client"), vec![client.clone()]);
    assert_eq!(
        r.iter().find(|x| x["type"] == "client").unwrap()["href"],
        format!("/clientes/{client}")
    );

    // Filtro por tipos.
    let (_, v) = ctx
        .request(
            "GET",
            "/api/search?q=incidente&types=todo",
            Some(&boss),
            None,
        )
        .await;
    assert!(
        v["results"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["type"] == "todo")
    );
}

#[tokio::test]
async fn client_role_sees_only_shared() {
    let Some(ctx) = ctx().await else { return };
    let owner = ctx.user("EDITOR", None).await;
    let a = ctx.client("Cliente A").await;
    let b = ctx.client("Cliente B").await;
    let ua = ctx.user("CLIENT", Some(&a)).await;
    let shared = process(&ctx, &ctx.org_id, "Manual de soporte", "x", None, None).await;
    let shared_b = process(&ctx, &ctx.org_id, "Manual de soporte B", "x", None, None).await;
    let internal = process(
        &ctx,
        &ctx.org_id,
        "Manual de soporte interno",
        "x",
        None,
        None,
    )
    .await;
    for (p, c) in [(&shared, &a), (&shared_b, &b)] {
        sqlx::query("INSERT INTO process_clients VALUES ($1, $2)")
            .bind(p)
            .bind(c)
            .execute(&ctx.state.pool)
            .await
            .unwrap();
    }
    bitacora(&ctx, "Manual de soporte bitácora", &[&shared]).await;
    let (_, t1) = ctx
        .request(
            "POST",
            "/api/todos",
            Some(&owner),
            Some(json!({"title": "Soporte visible", "visibleToClient": true, "clientId": a})),
        )
        .await;
    ctx.request(
        "POST",
        "/api/todos",
        Some(&owner),
        Some(json!({"title": "Soporte para B", "visibleToClient": true, "clientId": b})),
    )
    .await;
    ctx.request(
        "POST",
        "/api/todos",
        Some(&owner),
        Some(json!({"title": "Soporte interno"})),
    )
    .await;

    let r = search(&ctx, &ua, "soporte").await;
    assert_eq!(ids(&r, "process"), vec![shared.clone()], "{r:?}");
    assert_eq!(
        ids(&r, "todo"),
        vec![t1["id"].as_str().unwrap().to_string()]
    );
    assert!(ids(&r, "bitacora").is_empty());
    assert!(ids(&r, "client").is_empty());
    assert!(!ids(&r, "process").contains(&internal));
    let p = r.iter().find(|x| x["type"] == "process").unwrap();
    assert_eq!(p["href"], format!("/portal/procesos/{shared}"));
    let t = r.iter().find(|x| x["type"] == "todo").unwrap();
    assert!(t["href"].as_str().unwrap().starts_with("/portal/todos/"));
    let (_, v) = ctx
        .request("GET", "/api/search?q=pérez&types=client", Some(&ua), None)
        .await;
    assert_eq!(v, json!({"results": []}));
}
