//! Archivos: subida, descarga autorizada por el padre, borrado y limpieza.
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).

use axum::body::Body;
use axum::http::{Request, StatusCode, header};
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};

const PNG: &[u8] = &[
    0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 0x0D, b'I', b'H', b'D', b'R', 0, 0, 0,
    1, 0, 0, 0, 1, 8, 6, 0, 0, 0,
];
const SVG: &[u8] = b"<?xml version=\"1.0\"?>\n<svg xmlns=\"http://www.w3.org/2000/svg\" onload=\"alert(document.cookie)\"><script>alert(1)</script></svg>";

fn multipart(name: &str, content_type: &str, data: &[u8]) -> (String, Vec<u8>) {
    let boundary = "----kimeku-test-boundary-7MA4YWxkTrZu0gW";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{name}\"\r\nContent-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(data);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    (format!("multipart/form-data; boundary={boundary}"), body)
}

async fn upload_to(
    app: &axum::Router,
    user: Option<&TestUser>,
    name: &str,
    content_type: &str,
    data: &[u8],
) -> (StatusCode, Value) {
    use tower::ServiceExt;
    let (ct, body) = multipart(name, content_type, data);
    let mut b = Request::builder()
        .method("POST")
        .uri("/api/files")
        .header(header::CONTENT_TYPE, ct);
    if let Some(u) = user {
        b = b
            .header(header::COOKIE, &u.cookie)
            .header("x-csrf-token", &u.csrf);
    }
    let resp = app
        .clone()
        .oneshot(b.body(Body::from(body)).unwrap())
        .await
        .unwrap();
    let status = resp.status();
    let bytes = axum::body::to_bytes(resp.into_body(), 1 << 20)
        .await
        .unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn upload(
    ctx: &TestCtx,
    user: Option<&TestUser>,
    name: &str,
    content_type: &str,
    data: &[u8],
) -> (StatusCode, Value) {
    upload_to(&ctx.app, user, name, content_type, data).await
}

async fn download(ctx: &TestCtx, user: &TestUser, id: &str) -> axum::response::Response {
    ctx.raw(
        Request::builder()
            .uri(format!("/api/files/{id}"))
            .header(header::COOKIE, &user.cookie)
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

async fn body_bytes(resp: axum::response::Response) -> Vec<u8> {
    axum::body::to_bytes(resp.into_body(), 1 << 24)
        .await
        .unwrap()
        .to_vec()
}

fn header_str(resp: &axum::response::Response, name: header::HeaderName) -> &str {
    resp.headers()
        .get(name)
        .map(|v| v.to_str().unwrap())
        .unwrap_or("")
}

async fn process(ctx: &TestCtx, title: &str, areas: &[&str], clients: &[&str]) -> String {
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

async fn area(ctx: &TestCtx) -> String {
    sqlx::query_scalar("INSERT INTO areas (org_id, name) VALUES ($1, 'Área') RETURNING id")
        .bind(&ctx.org_id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap()
}

/// Adjunta directamente (SQL) un archivo a un proceso.
async fn attach_to_process(ctx: &TestCtx, file_id: &str, process_id: &str) {
    sqlx::query("UPDATE files SET status = 'attached', attached_at = now() WHERE id = $1")
        .bind(file_id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO attachments (file_id, process_id) VALUES ($1, $2)")
        .bind(file_id)
        .bind(process_id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
}

/// Usuario de otra organización (con sesión).
async fn foreign_user(ctx: &TestCtx, role: &str) -> TestUser {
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
    TestUser {
        id,
        cookie: format!("{}={token}", kimeku_server::auth::SESSION_COOKIE),
        csrf,
    }
}

async fn storage_path(ctx: &TestCtx, id: &str) -> std::path::PathBuf {
    let key: String = sqlx::query_scalar("SELECT storage_key FROM files WHERE id = $1")
        .bind(id)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    ctx.state.config.data_dir.join("files").join(key)
}

#[tokio::test]
async fn upload_requires_editor() {
    let Some(ctx) = test_support::setup().await else {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
        return;
    };
    let (s, _) = upload(&ctx, None, "a.png", "image/png", PNG).await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    let viewer = ctx.user("VIEWER", None).await;
    let (s, _) = upload(&ctx, Some(&viewer), "a.png", "image/png", PNG).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    let c = ctx.client("Cliente").await;
    let client = ctx.user("CLIENT", Some(&c)).await;
    let (s, _) = upload(&ctx, Some(&client), "a.png", "image/png", PNG).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn upload_detects_type_by_content_and_ignores_client_content_type() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    // PNG enviado como text/html y con nombre .txt: se guarda como image/png.
    let (s, v) = upload(&ctx, Some(&ed), "foto.txt", "text/html", PNG).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["mimeType"], "image/png");
    assert_eq!(v["originalName"], "foto.txt");
    assert_eq!(v["sizeBytes"], PNG.len());
    let id = v["id"].as_str().unwrap().to_owned();

    // Texto declarado como image/png: se guarda como texto.
    let (s, v) = upload(&ctx, Some(&ed), "notas.csv", "image/png", b"a,b\n1,2\n").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["mimeType"], "text/csv");

    // Nombre con ruta: se limpia y nunca llega al disco.
    let (s, v) = upload(&ctx, Some(&ed), "../../etc/passwd.txt", "text/plain", b"x").await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["originalName"], "_.._etc_passwd.txt");

    let row: (String, String, i64, Vec<u8>, String) = sqlx::query_as(
        "SELECT status, uploaded_by, size_bytes, sha256, storage_key FROM files WHERE id = $1",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(row.0, "pending");
    assert_eq!(row.1, ed.id);
    assert_eq!(row.2, PNG.len() as i64);
    assert_eq!(row.3.len(), 32);
    assert!(!row.4.contains("foto"));
    let on_disk = std::fs::read(ctx.state.config.data_dir.join("files").join(&row.4)).unwrap();
    assert_eq!(on_disk, PNG);

    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'file' AND entity_id = $1 AND action = 'created' AND actor_id = $2",
    )
    .bind(&id)
    .bind(&ed.id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn upload_rejects_disallowed_types() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let exe = b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00\xff\xff\x00\x00";
    let (s, v) = upload(&ctx, Some(&ed), "foto.png", "image/png", exe).await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE, "{v}");
    let (s, _) = upload(
        &ctx,
        Some(&ed),
        "x.txt",
        "text/plain",
        b"<!DOCTYPE html><html><script>alert(1)</script></html>",
    )
    .await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let (s, _) = upload(&ctx, Some(&ed), "x.js", "text/plain", b"alert(1)").await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let (s, _) = upload(&ctx, Some(&ed), "x.txt", "text/plain", b"a\0b").await;
    assert_eq!(s, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    let (s, _) = upload(&ctx, Some(&ed), "x.txt", "text/plain", b"").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM files")
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
    // Sin temporales abandonados.
    let tmp = ctx.state.config.data_dir.join("tmp");
    assert_eq!(std::fs::read_dir(tmp).unwrap().count(), 0);
}

#[tokio::test]
async fn upload_over_limit_is_413() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let mut cfg = (*ctx.state.config).clone();
    cfg.max_upload_mb = 1;
    let state = kimeku_server::AppState::new(ctx.state.pool.clone(), cfg).unwrap();
    let app = kimeku_server::app(state);
    let ed = ctx.user("EDITOR", None).await;
    let big = vec![b'a'; 1024 * 1024 + 10];
    let (s, _) = upload_to(&app, Some(&ed), "grande.txt", "text/plain", &big).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    // Por encima del límite global (cabecera Content-Length) también.
    let huge = vec![b'a'; 3 * 1024 * 1024];
    let (s, _) = upload_to(&app, Some(&ed), "enorme.txt", "text/plain", &huge).await;
    assert_eq!(s, StatusCode::PAYLOAD_TOO_LARGE);
    // Justo en el límite: se acepta.
    let ok = vec![b'a'; 1024 * 1024];
    let (s, v) = upload_to(&app, Some(&ed), "justo.txt", "text/plain", &ok).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let tmp = ctx.state.config.data_dir.join("tmp");
    assert_eq!(std::fs::read_dir(tmp).unwrap().count(), 0);
}

#[tokio::test]
async fn svg_is_always_an_attachment_with_sandbox_csp() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let (s, v) = upload(&ctx, Some(&ed), "logo.svg", "image/png", SVG).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(v["mimeType"], "image/svg+xml");
    let id = v["id"].as_str().unwrap().to_owned();
    let p = process(&ctx, "Proceso", &[], &[]).await;
    attach_to_process(&ctx, &id, &p).await;

    let resp = download(&ctx, &ed, &id).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(header_str(&resp, header::CONTENT_TYPE), "image/svg+xml");
    assert!(
        header_str(&resp, header::CONTENT_DISPOSITION).starts_with("attachment;"),
        "{}",
        header_str(&resp, header::CONTENT_DISPOSITION)
    );
    assert!(header_str(&resp, header::CONTENT_DISPOSITION).contains("filename*=UTF-8''logo.svg"));
    assert_eq!(
        header_str(&resp, header::CONTENT_SECURITY_POLICY),
        "sandbox; default-src 'none'"
    );
    assert_eq!(header_str(&resp, header::X_CONTENT_TYPE_OPTIONS), "nosniff");
    assert_eq!(
        header_str(&resp, header::CACHE_CONTROL),
        "private, max-age=300"
    );
    assert_eq!(body_bytes(resp).await, SVG);

    // Un PNG puede mostrarse en línea; un texto, no.
    let (_, v) = upload(&ctx, Some(&ed), "ñandú foto.png", "image/png", PNG).await;
    let resp = download(&ctx, &ed, v["id"].as_str().unwrap()).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(header_str(&resp, header::CONTENT_TYPE), "image/png");
    let cd = header_str(&resp, header::CONTENT_DISPOSITION);
    assert!(cd.starts_with("inline;"), "{cd}");
    assert!(
        cd.contains("filename*=UTF-8''%C3%B1and%C3%BA%20foto.png"),
        "{cd}"
    );
    let (_, v) = upload(&ctx, Some(&ed), "n.md", "text/markdown", b"# hola").await;
    let resp = download(&ctx, &ed, v["id"].as_str().unwrap()).await;
    assert_eq!(
        header_str(&resp, header::CONTENT_TYPE),
        "text/markdown; charset=utf-8"
    );
    assert!(header_str(&resp, header::CONTENT_DISPOSITION).starts_with("attachment;"));
}

#[tokio::test]
async fn pending_files_are_visible_only_to_the_uploader() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;
    let admin = ctx.user("ADMIN", None).await;
    let (_, v) = upload(&ctx, Some(&ed), "a.png", "image/png", PNG).await;
    let id = v["id"].as_str().unwrap().to_owned();

    let resp = download(&ctx, &ed, &id).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(body_bytes(resp).await, PNG);
    assert_eq!(
        download(&ctx, &other, &id).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        download(&ctx, &admin, &id).await.status(),
        StatusCode::NOT_FOUND
    );
    let foreign = foreign_user(&ctx, "ADMIN").await;
    assert_eq!(
        download(&ctx, &foreign, &id).await.status(),
        StatusCode::NOT_FOUND
    );
    let (s, _) = ctx
        .request("GET", &format!("/api/files/{id}"), None, None)
        .await;
    assert_eq!(s, StatusCode::UNAUTHORIZED);
    assert_eq!(
        download(&ctx, &ed, "no-existe").await.status(),
        StatusCode::NOT_FOUND
    );
    // Las descargas de pendientes no se registran.
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_id = $1 AND action = 'downloaded'",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn attached_files_follow_the_parent_permissions() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let viewer = ctx.user("VIEWER", None).await;
    let c1 = ctx.client("C1").await;
    let c2 = ctx.client("C2").await;
    let client1 = ctx.user("CLIENT", Some(&c1)).await;
    let client2 = ctx.user("CLIENT", Some(&c2)).await;
    let a = area(&ctx).await;

    let shared = process(&ctx, "Compartido", &[], &[&c1]).await;
    let restricted = process(&ctx, "Restringido", &[&a], &[]).await;

    let (_, v) = upload(
        &ctx,
        Some(&ed),
        "a.pdf",
        "application/pdf",
        b"%PDF-1.7\n%...",
    )
    .await;
    assert_eq!(v["mimeType"], "application/pdf");
    let f_shared = v["id"].as_str().unwrap().to_owned();
    attach_to_process(&ctx, &f_shared, &shared).await;
    let (_, v) = upload(&ctx, Some(&ed), "b.png", "image/png", PNG).await;
    let f_restricted = v["id"].as_str().unwrap().to_owned();
    attach_to_process(&ctx, &f_restricted, &restricted).await;

    // Proceso compartido con C1: el CLIENT de C1 lo descarga, el de C2 no.
    let resp = download(&ctx, &client1, &f_shared).await;
    assert_eq!(resp.status(), StatusCode::OK);
    assert_eq!(header_str(&resp, header::CONTENT_TYPE), "application/pdf");
    assert!(header_str(&resp, header::CONTENT_DISPOSITION).starts_with("inline;"));
    assert_eq!(
        download(&ctx, &client2, &f_shared).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        download(&ctx, &viewer, &f_shared).await.status(),
        StatusCode::OK
    );

    // Proceso con áreas: quien no es miembro (ni autor) no lo ve.
    assert_eq!(
        download(&ctx, &viewer, &f_restricted).await.status(),
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        download(&ctx, &client1, &f_restricted).await.status(),
        StatusCode::NOT_FOUND
    );
    sqlx::query("INSERT INTO area_members (area_id, user_id) VALUES ($1, $2)")
        .bind(&a)
        .bind(&viewer.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(
        download(&ctx, &viewer, &f_restricted).await.status(),
        StatusCode::OK
    );

    // Otra organización: 404.
    let foreign = foreign_user(&ctx, "ADMIN").await;
    assert_eq!(
        download(&ctx, &foreign, &f_shared).await.status(),
        StatusCode::NOT_FOUND
    );

    // Las descargas de adjuntos quedan registradas.
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'file' AND entity_id = $1 AND action = 'downloaded'",
    )
    .bind(&f_shared)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn client_cannot_download_bitacora_files() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let c1 = ctx.client("C1").await;
    let client = ctx.user("CLIENT", Some(&c1)).await;
    let p = process(&ctx, "Compartido", &[], &[&c1]).await;
    let (_, v) = upload(&ctx, Some(&ed), "a.png", "image/png", PNG).await;
    let fid = v["id"].as_str().unwrap().to_owned();
    let (s, v) = ctx
        .request(
            "POST",
            "/api/bitacora",
            Some(&ed),
            Some(json!({ "title": "B", "processIds": [p], "fileIds": [fid] })),
        )
        .await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    assert_eq!(download(&ctx, &ed, &fid).await.status(), StatusCode::OK);
    assert_eq!(
        download(&ctx, &client, &fid).await.status(),
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn delete_pending_only_by_uploader() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let other = ctx.user("ADMIN", None).await;
    let (_, v) = upload(&ctx, Some(&ed), "a.png", "image/png", PNG).await;
    let id = v["id"].as_str().unwrap().to_owned();
    let path = storage_path(&ctx, &id).await;
    assert!(path.exists());

    let (s, _) = ctx
        .request("DELETE", &format!("/api/files/{id}"), Some(&other), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/files/{id}"), Some(&ed), None)
        .await;
    assert_eq!(s, StatusCode::NO_CONTENT);
    assert!(!path.exists());
    assert_eq!(
        download(&ctx, &ed, &id).await.status(),
        StatusCode::NOT_FOUND
    );
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_id = $1 AND action = 'deleted'",
    )
    .bind(&id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 1);

    // Un archivo ya adjunto no se borra por aquí.
    let (_, v) = upload(&ctx, Some(&ed), "b.png", "image/png", PNG).await;
    let id2 = v["id"].as_str().unwrap().to_owned();
    let p = process(&ctx, "P", &[], &[]).await;
    attach_to_process(&ctx, &id2, &p).await;
    let (s, _) = ctx
        .request("DELETE", &format!("/api/files/{id2}"), Some(&ed), None)
        .await;
    assert_eq!(s, StatusCode::CONFLICT);
    let (s, _) = ctx
        .request("DELETE", &format!("/api/files/{id2}"), Some(&other), None)
        .await;
    assert_eq!(s, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn gc_removes_old_pending_and_orphans() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let (_, v) = upload(&ctx, Some(&ed), "viejo.png", "image/png", PNG).await;
    let old = v["id"].as_str().unwrap().to_owned();
    let (_, v) = upload(&ctx, Some(&ed), "nuevo.png", "image/png", PNG).await;
    let fresh = v["id"].as_str().unwrap().to_owned();
    let (_, v) = upload(&ctx, Some(&ed), "adjunto.png", "image/png", PNG).await;
    let attached = v["id"].as_str().unwrap().to_owned();
    let (_, v) = upload(&ctx, Some(&ed), "huerfano.png", "image/png", PNG).await;
    let orphan_row = v["id"].as_str().unwrap().to_owned();
    let p = process(&ctx, "P", &[], &[]).await;
    attach_to_process(&ctx, &attached, &p).await;
    sqlx::query("UPDATE files SET created_at = now() - interval '25 hours' WHERE id = ANY($1)")
        .bind(vec![old.clone(), attached.clone()])
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    // Fila "attached" sin adjunto (su padre se borró).
    sqlx::query("UPDATE files SET status = 'attached' WHERE id = $1")
        .bind(&orphan_row)
        .execute(&ctx.state.pool)
        .await
        .unwrap();

    let old_path = storage_path(&ctx, &old).await;
    let fresh_path = storage_path(&ctx, &fresh).await;
    let attached_path = storage_path(&ctx, &attached).await;
    let orphan_row_path = storage_path(&ctx, &orphan_row).await;

    // Archivos en disco sin fila: uno viejo (se borra) y uno reciente (se respeta).
    let dir = ctx.state.config.data_dir.join("files/2020/01");
    std::fs::create_dir_all(&dir).unwrap();
    let stale = dir.join("0190c7a0-0000-7000-8000-000000000001");
    let recent = dir.join("0190c7a0-0000-7000-8000-000000000002");
    let weird = dir.join("no-es-un-uuid");
    for f in [&stale, &recent, &weird] {
        std::fs::write(f, b"x").unwrap();
    }
    let two_hours_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(7200);
    for f in [&stale, &weird] {
        std::fs::File::options()
            .write(true)
            .open(f)
            .unwrap()
            .set_modified(two_hours_ago)
            .unwrap();
    }
    // Enlace simbólico viejo hacia fuera: nunca se sigue ni se borra su destino.
    let outside = ctx.state.config.data_dir.join("fuera.txt");
    std::fs::write(&outside, b"no tocar").unwrap();
    let link = dir.join("0190c7a0-0000-7000-8000-000000000003");
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    // Temporal abandonado.
    let tmp_old = ctx
        .state
        .config
        .data_dir
        .join("tmp/0190c7a0-0000-7000-8000-000000000004");
    std::fs::write(&tmp_old, b"x").unwrap();
    std::fs::File::options()
        .write(true)
        .open(&tmp_old)
        .unwrap()
        .set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(90_000))
        .unwrap();

    let stats = kimeku_server::jobs::files_gc::run_once(&ctx.state)
        .await
        .unwrap()
        .expect("lock obtenido");
    assert_eq!(stats.rows_deleted, 2, "{stats:?}");

    let remaining: Vec<String> = sqlx::query_scalar("SELECT id FROM files ORDER BY id")
        .fetch_all(&ctx.state.pool)
        .await
        .unwrap();
    let mut expected = vec![fresh.clone(), attached.clone()];
    expected.sort();
    assert_eq!(remaining, expected);
    assert!(!old_path.exists());
    assert!(!orphan_row_path.exists());
    assert!(fresh_path.exists());
    assert!(attached_path.exists());
    assert!(!stale.exists());
    assert!(recent.exists());
    assert!(weird.exists());
    assert!(std::fs::symlink_metadata(&link).is_ok());
    assert!(outside.exists());
    assert!(!tmp_old.exists());

    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE entity_type = 'file' AND action = 'deleted' AND actor_kind = 'system'",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(n, 2);
}

#[tokio::test]
async fn openapi_documents_file_routes() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let (s, v) = ctx.request("GET", "/api/openapi.json", None, None).await;
    assert_eq!(s, StatusCode::OK);
    assert!(v["paths"]["/api/files"]["post"].is_object());
    assert!(v["paths"]["/api/files/{id}"]["get"].is_object());
    assert!(v["paths"]["/api/files/{id}"]["delete"].is_object());
    assert!(v["paths"]["/api/bitacora/{id}/versions/{version}"]["get"].is_object());
    assert!(v["paths"]["/api/historial/steps/{step_id}/comments"]["post"].is_object());
}

#[tokio::test]
async fn pending_upload_quota_per_user() {
    let Some(ctx) = test_support::setup().await else {
        return;
    };
    let ed = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;
    let insert_pending = |n: i64, size: i64, user: String| {
        let pool = ctx.state.pool.clone();
        let org = ctx.org_id.clone();
        async move {
            sqlx::query(
                "INSERT INTO files (org_id, uploaded_by, storage_key, original_name, mime_type, size_bytes, sha256, status)
                 SELECT $1, $2, 'quota/' || gen_random_uuid()::text, 'x.png', 'image/png', $3, '\\x00'::bytea, 'pending'
                 FROM generate_series(1, $4)",
            )
            .bind(&org)
            .bind(&user)
            .bind(size)
            .bind(n)
            .execute(&pool)
            .await
            .unwrap();
        }
    };
    // 99 pendientes: aún cabe uno más; el 101.º se rechaza.
    insert_pending(99, 10, ed.id.clone()).await;
    let (s, v) = upload(&ctx, Some(&ed), "a.png", "image/png", PNG).await;
    assert_eq!(s, StatusCode::CREATED, "{v}");
    let (s, _) = upload(&ctx, Some(&ed), "b.png", "image/png", PNG).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    // Otro usuario no se ve afectado... salvo por bytes: 1 GiB pendiente también bloquea.
    let (s, _) = upload(&ctx, Some(&other), "c.png", "image/png", PNG).await;
    assert_eq!(s, StatusCode::CREATED);
    insert_pending(1, 1024 * 1024 * 1024, other.id.clone()).await;
    let (s, _) = upload(&ctx, Some(&other), "d.png", "image/png", PNG).await;
    assert_eq!(s, StatusCode::TOO_MANY_REQUESTS);
    // Al adjuntarse o borrarse, el cupo se libera.
    sqlx::query("DELETE FROM files WHERE uploaded_by = $1 AND storage_key LIKE 'quota/%'")
        .bind(&other.id)
        .execute(&ctx.state.pool)
        .await
        .unwrap();
    let (s, _) = upload(&ctx, Some(&other), "e.png", "image/png", PNG).await;
    assert_eq!(s, StatusCode::CREATED);
}
