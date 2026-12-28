//! Endpoints del panel y capacidades: feed de actividad para no ADMIN, conteos de
//! actividades, subordinados, scopes concedibles, flags `can*` e inicio de un historial
//! desde una actividad. Requiere KIMEKU_TEST_DATABASE_URL (si no está, se omiten).

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

macro_rules! ctx {
    () => {
        match test_support::setup().await {
            Some(c) => c,
            None => {
                eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
                return;
            }
        }
    };
}

async fn area(ctx: &TestCtx) -> String {
    sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Área') RETURNING id")
        .bind(&ctx.org_id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
}

async fn create_process(ctx: &TestCtx, u: &TestUser, title: &str, areas: &[&str]) -> String {
    let (s, v) = ctx
        .request(
            "POST",
            "/api/processes",
            Some(u),
            Some(json!({ "title": title, "areaIds": areas })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v["id"].as_str().unwrap().to_owned()
}

async fn create_todo(ctx: &TestCtx, u: &TestUser, body: Value) -> Value {
    let (s, v) = ctx.request("POST", "/api/todos", Some(u), Some(body)).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    v
}

/// Nodo del organigrama para `user` bajo `parent`.
async fn node(ctx: &TestCtx, user: &TestUser, parent: Option<&str>) -> String {
    sqlx::query_scalar(
        "INSERT INTO org_nodes (org_id, name, title, parent_id, user_id)
         VALUES ($1, 'Puesto', 'Cargo', $2, $3) RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(parent)
    .bind(&user.id)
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

/// Ids de entidad del feed de `u` (todas las páginas).
async fn feed_entities(ctx: &TestCtx, u: &TestUser) -> Vec<(String, String)> {
    let (s, v) = ctx
        .request("GET", "/api/activity/feed?limit=200", Some(u), None)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["entityType"].as_str().unwrap().to_owned(),
                i["entityId"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

fn has(feed: &[(String, String)], kind: &str, id: &str) -> bool {
    feed.iter().any(|(k, i)| k == kind && i == id)
}

async fn with_key(ctx: &TestCtx, uri: &str, key: &str) -> (StatusCode, Value) {
    let resp = ctx
        .raw(
            Request::builder()
                .uri(uri)
                .header(header::AUTHORIZATION, format!("Bearer {key}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await;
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
async fn activity_feed_respects_visibility() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let boss = ctx.user("EDITOR", None).await;
    let sub = ctx.user("EDITOR", None).await;
    let peer = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let boss_node = node(&ctx, &boss, None).await;
    node(&ctx, &sub, Some(&boss_node)).await;
    node(&ctx, &peer, None).await;

    let a = area(&ctx).await;
    let open = create_process(&ctx, &admin, "Abierto", &[]).await;
    let restricted = create_process(&ctx, &admin, "Restringido", &[&a]).await;

    // Bitácoras: una vinculada al proceso abierto y otra al restringido.
    let (_, b_open) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&admin),
            Some(json!({ "title": "B abierta", "processIds": [open] })),
        )
        .await;
    let (_, b_restr) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&admin),
            Some(json!({ "title": "B restringida", "processIds": [restricted] })),
        )
        .await;
    let b_open = b_open["id"].as_str().unwrap().to_owned();
    let b_restr = b_restr["id"].as_str().unwrap().to_owned();

    // Actividades: del jefe, del subordinado y de un par.
    let t_boss = create_todo(&ctx, &boss, json!({ "title": "Del jefe" })).await;
    let t_sub = create_todo(&ctx, &sub, json!({ "title": "Del subordinado" })).await;
    let t_peer = create_todo(&ctx, &peer, json!({ "title": "Del par" })).await;
    let (t_boss, t_sub, t_peer) = (
        t_boss["id"].as_str().unwrap().to_owned(),
        t_sub["id"].as_str().unwrap().to_owned(),
        t_peer["id"].as_str().unwrap().to_owned(),
    );

    // Historiales: del subordinado sobre el proceso abierto; del admin sobre el restringido.
    let (s, h_sub) = ctx
        .request(
            "POST",
            "/api/historial",
            Some(&sub),
            Some(json!({ "processId": open, "title": "Ejecución" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{h_sub}");
    let h_sub = h_sub["id"].as_str().unwrap().to_owned();
    let (_, h_admin) = ctx
        .request(
            "POST",
            "/api/historial",
            Some(&admin),
            Some(json!({ "processId": restricted, "title": "Restringida" })),
        )
        .await;
    let h_admin = h_admin["id"].as_str().unwrap().to_owned();

    // Otra organización.
    let other = foreign_admin(&ctx).await;
    let (s, foreign) = ctx
        .request(
            "POST",
            "/api/processes",
            Some(&other),
            Some(json!({ "title": "Ajeno" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    let foreign = foreign["id"].as_str().unwrap().to_owned();

    let f = feed_entities(&ctx, &boss).await;
    assert!(has(&f, "process", &open));
    assert!(!has(&f, "process", &restricted), "regla de áreas");
    assert!(has(&f, "bitacora", &b_open));
    assert!(!has(&f, "bitacora", &b_restr));
    assert!(has(&f, "todo", &t_boss));
    assert!(has(&f, "todo", &t_sub), "subordinado");
    assert!(!has(&f, "todo", &t_peer), "no subordinado");
    assert!(has(&f, "historial", &h_sub));
    assert!(!has(&f, "historial", &h_admin));
    assert!(!has(&f, "process", &foreign), "otra organización");
    assert!(f.iter().all(|(k, _)| k != "api_key" && k != "user"));

    // El subordinado no ve las actividades de su jefe; el par no ve las del subordinado.
    let f = feed_entities(&ctx, &sub).await;
    assert!(has(&f, "todo", &t_sub));
    assert!(!has(&f, "todo", &t_boss));
    let f = feed_entities(&ctx, &peer).await;
    assert!(!has(&f, "todo", &t_sub));
    assert!(!has(&f, "historial", &h_sub));
    assert!(has(&f, "todo", &t_peer));

    // VIEWER: procesos y bitácoras visibles.
    let f = feed_entities(&ctx, &viewer).await;
    assert!(has(&f, "process", &open));
    assert!(!has(&f, "process", &restricted));

    // Miembro del área: ahora sí ve el proceso restringido.
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&a)
        .bind(&viewer.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let f = feed_entities(&ctx, &viewer).await;
    assert!(has(&f, "process", &restricted));
    assert!(has(&f, "bitacora", &b_restr));

    // ADMIN: todo lo de su organización, nada de la otra.
    let f = feed_entities(&ctx, &admin).await;
    assert!(has(&f, "todo", &t_peer) && has(&f, "historial", &h_admin));
    assert!(!has(&f, "process", &foreign));
    let f = feed_entities(&ctx, &other).await;
    assert!(has(&f, "process", &foreign));
    assert!(!has(&f, "process", &open));

    // Forma de una entrada.
    let (_, v) = ctx
        .request("GET", "/api/activity/feed?limit=200", Some(&boss), None)
        .await;
    let item = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["entityId"] == t_sub.as_str())
        .unwrap()
        .clone();
    assert_eq!(item["entityTitle"], "Del subordinado");
    assert_eq!(item["action"], "created");
    assert_eq!(item["actorId"], sub.id.as_str());
    assert_eq!(item["actorKind"], "user");
    assert!(item.get("before").is_none() && item.get("after").is_none());

    // Paginación.
    let (s, p1) = ctx
        .request("GET", "/api/activity/feed?limit=2", Some(&boss), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(p1["items"].as_array().unwrap().len(), 2);
    let cursor = p1["nextCursor"].as_i64().unwrap();
    let (_, p2) = ctx
        .request(
            "GET",
            &format!("/api/activity/feed?limit=2&cursor={cursor}"),
            Some(&boss),
            None,
        )
        .await;
    let first_ids: Vec<i64> = p1["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_i64().unwrap())
        .collect();
    assert!(
        p2["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["id"].as_i64().unwrap() < *first_ids.iter().min().unwrap())
    );

    // CLIENT 403, anónimo 401; `/api/activity` sigue siendo solo ADMIN.
    let (s, _) = ctx
        .request("GET", "/api/activity/feed", Some(&client), None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx.request("GET", "/api/activity/feed", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let (s, _) = ctx.request("GET", "/api/activity", Some(&boss), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn todo_counts_mine_and_team() {
    let ctx = ctx!();
    let boss = ctx.user("EDITOR", None).await;
    let sub = ctx.user("EDITOR", None).await;
    let subsub = ctx.user("VIEWER", None).await;
    let peer = ctx.user("EDITOR", None).await;
    let boss_node = node(&ctx, &boss, None).await;
    let sub_node = node(&ctx, &sub, Some(&boss_node)).await;
    node(&ctx, &subsub, Some(&sub_node)).await;
    node(&ctx, &peer, None).await;

    create_todo(
        &ctx,
        &sub,
        json!({ "title": "Vencida", "dueAt": "2020-01-01T00:00:00Z" }),
    )
    .await;
    let t = create_todo(&ctx, &sub, json!({ "title": "En curso" })).await;
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/todos/{}/start", t["id"].as_str().unwrap()),
            Some(&sub),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    create_todo(&ctx, &subsub, json!({ "title": "De abajo" })).await;
    create_todo(&ctx, &peer, json!({ "title": "Del par" })).await;
    create_todo(&ctx, &boss, json!({ "title": "Mía" })).await;

    let (s, v) = ctx
        .request("GET", "/api/todos/counts", Some(&sub), None)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(
        v,
        json!({"pending": 1, "inProgress": 1, "completed": 0, "cancelled": 0, "overdue": 1, "total": 2})
    );
    let (_, v) = ctx
        .request("GET", "/api/todos/counts?team=true", Some(&boss), None)
        .await;
    assert_eq!(
        v["total"], 3,
        "sub (2) + subsub (1), sin el par ni las mías"
    );
    assert_eq!(v["pending"], 2);
    let (_, v) = ctx
        .request("GET", "/api/todos/counts?team=true", Some(&peer), None)
        .await;
    assert_eq!(v["total"], 0);

    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let (s, _) = ctx
        .request("GET", "/api/todos/counts", Some(&client), None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx.request("GET", "/api/todos/counts", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn subordinates_are_recursive_and_scoped() {
    let ctx = ctx!();
    let boss = ctx.user("EDITOR", None).await;
    let sub = ctx.user("EDITOR", None).await;
    let subsub = ctx.user("VIEWER", None).await;
    let peer = ctx.user("EDITOR", None).await;
    let disabled = ctx.user("VIEWER", None).await;
    let boss_node = node(&ctx, &boss, None).await;
    let sub_node = node(&ctx, &sub, Some(&boss_node)).await;
    // Un puesto vacante intermedio no corta la cadena.
    let vacant: String = sqlx::query_scalar(
        "INSERT INTO org_nodes (org_id, name, parent_id) VALUES ($1, 'Vacante', $2) RETURNING id",
    )
    .bind(&ctx.org_id)
    .bind(&sub_node)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    node(&ctx, &subsub, Some(&vacant)).await;
    node(&ctx, &disabled, Some(&boss_node)).await;
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(&disabled.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    node(&ctx, &peer, None).await;

    let ids = |v: &Value| -> Vec<String> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["userId"].as_str().unwrap().to_owned())
            .collect()
    };
    let (s, v) = ctx
        .request("GET", "/api/org-nodes/subordinates", Some(&boss), None)
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let mut got = ids(&v);
    got.sort();
    let mut want = vec![sub.id.clone(), subsub.id.clone()];
    want.sort();
    assert_eq!(got, want);
    assert_eq!(v["items"][0]["title"], "Cargo");
    let (_, v) = ctx
        .request("GET", "/api/org-nodes/subordinates", Some(&sub), None)
        .await;
    assert_eq!(ids(&v), vec![subsub.id.clone()]);
    let (_, v) = ctx
        .request("GET", "/api/org-nodes/subordinates", Some(&peer), None)
        .await;
    assert!(ids(&v).is_empty());
    // Fuera del organigrama: vacío.
    let loose = ctx.user("EDITOR", None).await;
    let (_, v) = ctx
        .request("GET", "/api/org-nodes/subordinates", Some(&loose), None)
        .await;
    assert!(ids(&v).is_empty());
    // Otra organización: no ve a nadie de esta.
    let other = foreign_admin(&ctx).await;
    let (_, v) = ctx
        .request("GET", "/api/org-nodes/subordinates", Some(&other), None)
        .await;
    assert!(ids(&v).is_empty());

    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let (s, _) = ctx
        .request("GET", "/api/org-nodes/subordinates", Some(&client), None)
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn grantable_scopes_by_role() {
    let ctx = ctx!();
    let scopes = |v: &Value| -> Vec<String> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|s| s["scope"].as_str().unwrap().to_owned())
            .collect()
    };
    let viewer = ctx.user("VIEWER", None).await;
    let (s, v) = ctx
        .request("GET", "/api/auth/scopes", Some(&viewer), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    let got = scopes(&v);
    assert!(!got.is_empty() && got.iter().all(|s| s.starts_with("read:")));
    assert!(v.as_array().unwrap().iter().all(|s| s["readOnly"] == true));
    assert_eq!(v[0]["label"], "Leer procesos y catálogos");

    let editor = ctx.user("EDITOR", None).await;
    let (_, v) = ctx
        .request("GET", "/api/auth/scopes", Some(&editor), None)
        .await;
    let got = scopes(&v);
    assert!(got.contains(&"execute:flows".to_owned()));
    assert!(!got.contains(&"admin".to_owned()));

    let admin = ctx.user("ADMIN", None).await;
    let (_, v) = ctx
        .request("GET", "/api/auth/scopes", Some(&admin), None)
        .await;
    assert_eq!(scopes(&v).len(), 14);
    assert!(scopes(&v).contains(&"admin".to_owned()));

    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let (s, v) = ctx
        .request("GET", "/api/auth/scopes", Some(&client), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v, json!([]));
    let (s, _) = ctx.request("GET", "/api/auth/scopes", None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    // Con una API key no se crean claves: nada que conceder.
    let (s, k) = ctx
        .request(
            "POST",
            "/api/api-keys",
            Some(&admin),
            Some(json!({ "name": "k", "scopes": ["admin"] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{k}");
    let (s, v) = with_key(&ctx, "/api/auth/scopes", k["key"].as_str().unwrap()).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v, json!([]));
}

#[tokio::test]
async fn capability_flags() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let boss = ctx.user("EDITOR", None).await;
    let owner = ctx.user("EDITOR", None).await;
    let peer = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let boss_node = node(&ctx, &boss, None).await;
    node(&ctx, &owner, Some(&boss_node)).await;

    // Proceso: canEdit / canDelete.
    let p = create_process(&ctx, &admin, "P", &[]).await;
    for (u, edit, delete) in [
        (&admin, true, true),
        (&boss, true, false),
        (&viewer, false, false),
    ] {
        let (s, v) = ctx
            .request("GET", &format!("/api/processes/{p}"), Some(u), None)
            .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["canEdit"], edit);
        assert_eq!(v["canDelete"], delete);
    }

    // Actividad: el dueño edita y transiciona; su jefe solo lee.
    let t = create_todo(&ctx, &owner, json!({ "title": "T" })).await;
    assert_eq!(t["canEdit"], true);
    assert_eq!(t["canTransition"], true);
    let tid = t["id"].as_str().unwrap();
    let (s, v) = ctx
        .request("GET", &format!("/api/todos/{tid}"), Some(&boss), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["canEdit"], false);
    assert_eq!(v["canTransition"], false);
    let (s, _) = ctx
        .request("GET", &format!("/api/todos/{tid}"), Some(&peer), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (_, team) = ctx
        .request("GET", "/api/todos/team", Some(&boss), None)
        .await;
    assert_eq!(team[0]["todos"][0]["canEdit"], false);
    let (_, mine) = ctx.request("GET", "/api/todos", Some(&owner), None).await;
    assert_eq!(mine["items"][0]["canTransition"], true);

    // Historial: el dueño y su jefe (organigrama) ejecutan; un par o un VIEWER no.
    let (s, h) = ctx
        .request(
            "POST",
            "/api/historial",
            Some(&owner),
            Some(json!({ "processId": p, "title": "H" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED);
    assert_eq!(h["canExecute"], true);
    let hid = h["id"].as_str().unwrap();
    for (u, exec) in [
        (&boss, true),
        (&peer, false),
        (&viewer, false),
        (&admin, true),
    ] {
        let (s, v) = ctx
            .request("GET", &format!("/api/historial/{hid}"), Some(u), None)
            .await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["canExecute"], exec, "{}", u.id);
    }
    // La regla del superior también se aplica al ejecutar.
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/{hid}/start"),
            Some(&peer),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/historial/{hid}/start"),
            Some(&boss),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["status"], "IN_PROGRESS");
    let step = v["steps"][0]["id"].as_str().unwrap().to_owned();
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{step}/start"),
            Some(&peer),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/historial/steps/{step}/start"),
            Some(&boss),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
}

#[tokio::test]
async fn start_historial_from_todo() {
    let ctx = ctx!();
    let admin = ctx.user("ADMIN", None).await;
    let owner = ctx.user("EDITOR", None).await;
    let boss = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let boss_node = node(&ctx, &boss, None).await;
    node(&ctx, &owner, Some(&boss_node)).await;
    let p = create_process(&ctx, &admin, "Proceso", &[]).await;

    let t = create_todo(
        &ctx,
        &owner,
        json!({ "title": "Cerrar mes", "processId": p }),
    )
    .await;
    let tid = t["id"].as_str().unwrap().to_owned();
    let uri = format!("/api/todos/{tid}/start-historial");

    // Solo el dueño: el jefe (lee) 403; otra organización 404; CLIENT 403; anónimo 401.
    let (s, _) = ctx.request("POST", &uri, Some(&boss), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let other = foreign_admin(&ctx).await;
    let (s, _) = ctx.request("POST", &uri, Some(&other), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let (s, _) = ctx.request("POST", &uri, Some(&client), None).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let (s, _) = ctx.request("POST", &uri, None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);

    let (s, v) = ctx
        .request(
            "POST",
            &uri,
            Some(&owner),
            Some(json!({ "notes": "inicio" })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let hid = v["historialId"].as_str().unwrap().to_owned();
    assert_eq!(v["todo"]["status"], "IN_PROGRESS");
    assert_eq!(v["todo"]["historialId"], hid.as_str());
    assert_eq!(v["todo"]["historialStatus"], "PENDING");

    let (s, h) = ctx
        .request("GET", &format!("/api/historial/{hid}"), Some(&owner), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(h["title"], "Cerrar mes");
    assert_eq!(h["processId"], p.as_str());
    assert_eq!(h["notes"], "inicio");

    // Evento STARTED y trazabilidad en ambas entidades.
    let (_, events) = ctx
        .request(
            "GET",
            &format!("/api/todos/{tid}/events"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(events[0]["type"], "STARTED");
    assert_eq!(events[0]["reason"], "historial iniciado");
    let todo_after: Value = sqlx::query_scalar(
        "SELECT after FROM activity_log WHERE entity_type = 'todo' AND entity_id = $1 AND action = 'historial_started'",
    )
    .bind(&tid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(todo_after["historialId"], hid.as_str());
    let h_after: Value = sqlx::query_scalar(
        "SELECT after FROM activity_log WHERE entity_type = 'historial' AND entity_id = $1 AND action = 'created'",
    )
    .bind(&hid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(h_after["todoId"], tid.as_str());

    // Una segunda vez: conflicto.
    let (s, _) = ctx.request("POST", &uri, Some(&owner), None).await;
    assert_eq!(s, StatusCode::CONFLICT);

    // Sin proceso → 400; proceso no visible → 400; terminada → 409; VIEWER → 403.
    let t2 = create_todo(&ctx, &owner, json!({ "title": "Sin proceso" })).await;
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/todos/{}/start-historial", t2["id"].as_str().unwrap()),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);

    let a = area(&ctx).await;
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&a)
        .bind(&owner.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let restricted = create_process(&ctx, &admin, "Restringido", &[&a]).await;
    let t3 = create_todo(
        &ctx,
        &owner,
        json!({ "title": "R", "processId": restricted }),
    )
    .await;
    sqlx::query("DELETE FROM area_members WHERE user_id = $1")
        .bind(&owner.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/todos/{}/start-historial", t3["id"].as_str().unwrap()),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let linked: Option<String> = sqlx::query_scalar("SELECT historial_id FROM todos WHERE id = $1")
        .bind(t3["id"].as_str().unwrap())
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert!(linked.is_none(), "sin cambios si falla");

    let t4 = create_todo(&ctx, &owner, json!({ "title": "Hecha", "processId": p })).await;
    let t4id = t4["id"].as_str().unwrap();
    ctx.request(
        "POST",
        &format!("/api/todos/{t4id}/complete"),
        Some(&owner),
        None,
    )
    .await;
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/todos/{t4id}/start-historial"),
            Some(&owner),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::CONFLICT);

    let tv = create_todo(&ctx, &viewer, json!({ "title": "V", "processId": p })).await;
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/todos/{}/start-historial", tv["id"].as_str().unwrap()),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN, "VIEWER no crea historiales");
}
