//! Bitácora: diff entre versiones, restauración y capacidades (`canEdit`, `canRestore`).
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).

use axum::http::StatusCode;
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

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

/// Crea una bitácora como `u` y la edita una vez (queda en la versión 2).
async fn bitacora_with_history(ctx: &TestCtx, u: &TestUser, processes: &[&str]) -> String {
    let (s, v) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(u),
            Some(json!({
                "title": "Original",
                "description": "uno\ndos\ntres",
                "processIds": processes,
            })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let id = v["id"].as_str().unwrap().to_owned();
    let (s, v) = ctx
        .request(
            "PATCH",
            &format!("/api/bitacora/{id}"),
            Some(u),
            Some(json!({
                "title": "Editada",
                "description": "uno\nDOS\ntres",
                "processIds": [],
                "note": "cambio",
            })),
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["version"], 2);
    id
}

#[tokio::test]
async fn diff_between_versions_and_current() {
    let Some(ctx) = test_support::setup().await else {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let p = process(&ctx, "P", &[]).await;
    let id = bitacora_with_history(&ctx, &ed, &[&p]).await;

    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/versions/1/diff/current"),
            Some(&ed),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["from"], 1);
    assert_eq!(v["to"], 2);
    let changes = v["changes"].as_array().unwrap();
    let fields: Vec<&str> = changes
        .iter()
        .map(|c| c["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, ["description", "processIds", "title"]);
    let desc = &changes[0]["lines"];
    assert!(
        desc.as_array()
            .unwrap()
            .iter()
            .any(|l| l["tag"] == "delete" && l["value"] == "dos")
    );
    assert!(
        desc.as_array()
            .unwrap()
            .iter()
            .any(|l| l["tag"] == "insert" && l["value"] == "DOS")
    );
    assert!(changes[1].get("lines").is_none());
    assert_eq!(changes[1]["old"], json!([p]));
    assert_eq!(changes[2]["new"], "Editada");

    // Misma versión: sin cambios. Numérica en ambos lados.
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/versions/2/diff/2"),
            Some(&ed),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["changes"], json!([]));

    // Versión inexistente o formato inválido → 404.
    for path in ["9/diff/current", "abc/diff/1", "0/diff/1"] {
        let (s, _) = ctx
            .request(
                "GET",
                &format!("/api/bitacora/{id}/versions/{path}"),
                Some(&ed),
                None,
            )
            .await;
        assert_eq!(s, StatusCode::NOT_FOUND, "{path}");
    }

    // Anónimo 401; otra organización 404; CLIENT 404.
    let uri = format!("/api/bitacora/{id}/versions/1/diff/current");
    let (s, _) = ctx.request("GET", &uri, None, None).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let other = foreign_admin(&ctx).await;
    let (s, _) = ctx.request("GET", &uri, Some(&other), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let c = ctx.client("C").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let (s, _) = ctx.request("GET", &uri, Some(&client), None).await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // La versión guardada tiene `data` tipado.
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/versions/1"),
            Some(&ed),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["data"]["title"], "Original");
    assert_eq!(v["data"]["processIds"], json!([p]));
    assert_eq!(v["data"]["attachments"], json!([]));
}

#[tokio::test]
async fn restore_creates_new_version_and_skips_invisible_processes() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let author = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let visible = process(&ctx, "Visible", &[]).await;
    let a = area(&ctx).await;
    let restricted = process(&ctx, "Restringido", &[&a]).await;
    // El ADMIN crea la bitácora con un proceso de un área ajena al autor.
    let id = bitacora_with_history(&ctx, &admin, &[&visible, &restricted]).await;

    // Detalle: capacidades.
    let (_, d) = ctx
        .request("GET", &format!("/api/bitacora/{id}"), Some(&admin), None)
        .await;
    assert_eq!(d["canEdit"], true);
    assert_eq!(d["canRestore"], true);
    assert_eq!(d["canDelete"], true);
    let (s, d) = ctx
        .request("GET", &format!("/api/bitacora/{id}"), Some(&author), None)
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(d["canEdit"], false, "no es el autor");
    assert_eq!(d["canRestore"], false);
    assert_eq!(d["canDelete"], false);

    // Un EDITOR que no es el autor → 403; otra organización → 404.
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/bitacora/{id}/versions/1/restore"),
            Some(&author),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let other = foreign_admin(&ctx).await;
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/bitacora/{id}/versions/1/restore"),
            Some(&other),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    // La versión vigente no se restaura; una inexistente → 404.
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/bitacora/{id}/versions/2/restore"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/bitacora/{id}/versions/7/restore"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);

    // El ADMIN restaura: todo vuelve, versión nueva, trazabilidad.
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/bitacora/{id}/versions/1/restore"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["restoredFrom"], 1);
    assert_eq!(v["skippedProcessIds"], json!([]));
    assert_eq!(v["bitacora"]["version"], 3);
    assert_eq!(v["bitacora"]["title"], "Original");
    assert_eq!(v["bitacora"]["description"], "uno\ndos\ntres");
    assert_eq!(v["bitacora"]["processes"].as_array().unwrap().len(), 2);
    assert_eq!(v["bitacora"]["versionsCount"], 2);
    let (before, after): (Value, Value) = sqlx::query_as(
        "SELECT before, after FROM activity_log
         WHERE entity_type = 'bitacora' AND entity_id = $1 AND action = 'restored'",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(before["title"], "Editada");
    assert_eq!(after["title"], "Original");
    assert_eq!(after["restoredFrom"], 1);
    // La instantánea previa quedó como versión 2.
    let (s, v) = ctx
        .request(
            "GET",
            &format!("/api/bitacora/{id}/versions/2"),
            Some(&admin),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["data"]["title"], "Editada");
    assert_eq!(v["note"], "restaurada la versión 1");
}

#[tokio::test]
async fn author_restore_skips_processes_no_longer_visible() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let author = ctx.user("EDITOR", None).await;
    let a = area(&ctx).await;
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&a)
        .bind(&author.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    // Recargar la sesión no es necesario: las áreas se leen en cada petición.
    let visible = process(&ctx, "Visible", &[]).await;
    let restricted = process(&ctx, "Del área", &[&a]).await;
    let id = bitacora_with_history(&ctx, &author, &[&visible, &restricted]).await;
    // El autor deja el área: el proceso restringido ya no le es visible.
    sqlx::query("DELETE FROM area_members WHERE area_id = $1 AND user_id = $2")
        .bind(&a)
        .bind(&author.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, v) = ctx
        .request(
            "POST",
            &format!("/api/bitacora/{id}/versions/1/restore"),
            Some(&author),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["skippedProcessIds"], json!([restricted]));
    let procs: Vec<&str> = v["bitacora"]["processes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["id"].as_str().unwrap())
        .collect();
    assert_eq!(procs, [visible.as_str()]);
    assert_eq!(v["bitacora"]["canRestore"], true);
    let after: Value = sqlx::query_scalar(
        "SELECT after FROM activity_log
         WHERE entity_type = 'bitacora' AND entity_id = $1 AND action = 'restored'",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(after["skippedProcessIds"], json!([restricted]));

    // VIEWER: puede leer, no restaurar.
    let viewer = ctx.user("VIEWER", None).await;
    let (_, d) = ctx
        .request("GET", &format!("/api/bitacora/{id}"), Some(&viewer), None)
        .await;
    assert_eq!(d["canEdit"], false);
    let (s, _) = ctx
        .request(
            "POST",
            &format!("/api/bitacora/{id}/versions/1/restore"),
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}
