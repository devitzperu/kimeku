//! `kimeku migrate-from-v0` contra un PostgreSQL real.
//!
//! Crea una base con el esquema de la v0.1.3 (`fixtures/v0_schema.sql`, el que genera
//! Prisma) y datos de ejemplo (`fixtures/v0_seed.sql`), instala una 0.2 con `kimeku setup`
//! e importa. Requiere `KIMEKU_TEST_DATABASE_URL` (superusuario); sin ella se omite.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use axum::body::Body;
use axum::http::{Request, header};
use serde_json::{Value, json};
use sqlx::PgPool;
use tower::ServiceExt;

static COUNTER: AtomicU32 = AtomicU32::new(0);

const ANA_PASSWORD: &str = "clave-de-ana-en-la-v0";
const V0_KEY: &str = "dia_AbC-_x_c2VjcmV0by1kZS1sYS12MC1jb24tYmFzZTY0dXJs";

fn kimeku(dir: &Path, args: &[&str]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_kimeku"));
    cmd.arg("--dir").arg(dir).args(args);
    for (k, _) in std::env::vars() {
        if k.starts_with("KIMEKU_") {
            cmd.env_remove(k);
        }
    }
    cmd.env("NO_COLOR", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd.output().unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// Instalación 0.2 + base v0, ambas temporales (se borran al soltarlas).
struct Env {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    uploads: PathBuf,
    name: String,
    v0_name: String,
    admin_url: String,
}

impl Env {
    fn new(admin_url: String) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("kimeku");
        let uploads = tmp.path().join("uploads");
        let name = format!(
            "kmkm_{}_{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst),
            jiff::Timestamp::now().as_millisecond() % 1_000_000_000
        );
        Self {
            _tmp: tmp,
            dir,
            uploads,
            v0_name: format!("{name}_v0"),
            name,
            admin_url,
        }
    }

    fn v0_url(&self) -> String {
        let mut u = url::Url::parse(&self.admin_url).unwrap();
        u.set_path(&self.v0_name);
        u.to_string()
    }

    fn setup(&self) {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
            .to_string();
        let o = kimeku(
            &self.dir,
            &[
                "setup",
                "--yes",
                "--admin-url",
                &self.admin_url,
                "--db-user",
                &self.name,
                "--db-name",
                &self.name,
                "--port",
                &port,
                "--admin-email",
                "admin@example.com",
                "--org-name",
                "Org de prueba",
            ],
        );
        assert!(o.status.success(), "{}", text(&o));
    }

    /// Base v0 con esquema + datos, contraseñas bcrypt reales y archivos subidos.
    async fn create_v0(&self) {
        let admin = PgPool::connect(&self.admin_url).await.unwrap();
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "CREATE DATABASE {} ENCODING 'UTF8'",
            self.v0_name
        )))
        .execute(&admin)
        .await
        .unwrap();
        admin.close().await;
        let v0 = PgPool::connect(&self.v0_url()).await.unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(include_str!("fixtures/v0_schema.sql")))
            .execute(&v0)
            .await
            .unwrap();
        sqlx::raw_sql(sqlx::AssertSqlSafe(include_str!("fixtures/v0_seed.sql")))
            .execute(&v0)
            .await
            .unwrap();
        let ana = bcrypt::hash(ANA_PASSWORD, 4).unwrap();
        let other = bcrypt::hash("otra-clave-cualquiera", 4).unwrap();
        sqlx::query("UPDATE \"User\" SET password = CASE WHEN id = 'u_ana' THEN $1 ELSE $2 END")
            .bind(&ana)
            .bind(&other)
            .execute(&v0)
            .await
            .unwrap();
        sqlx::query("UPDATE \"ApiKey\" SET \"hashedKey\" = $1 WHERE id = 'k_1'")
            .bind(bcrypt::hash(V0_KEY, 4).unwrap())
            .execute(&v0)
            .await
            .unwrap();
        v0.close().await;

        let month = self.uploads.join("2026-01");
        std::fs::create_dir_all(&month).unwrap();
        std::fs::write(month.join("111-aaaa-nota.md"), "# hola\n").unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&[0u8; 32]);
        std::fs::write(month.join("222-bbbb-foto.png"), &png).unwrap();
        std::fs::write(
            month.join("333-cccc-virus.txt"),
            b"MZ\x90\x00\x03\x00\x00\x00",
        )
        .unwrap();
        // Enlace simbólico a un archivo fuera de uploads: nunca se sigue.
        let outside = self._tmp.path().join("fuera.txt");
        std::fs::write(&outside, "secreto").unwrap();
        std::os::unix::fs::symlink(&outside, month.join("enlace.txt")).unwrap();
    }

    fn migrate(&self, extra: &[&str]) -> Output {
        let v0 = self.v0_url();
        let uploads = self.uploads.to_str().unwrap().to_owned();
        let mut args = vec![
            "--json",
            "migrate-from-v0",
            "--from",
            &v0,
            "--uploads-dir",
            &uploads,
        ];
        args.extend_from_slice(extra);
        kimeku(&self.dir, &args)
    }

    async fn pool(&self) -> PgPool {
        let cfg = kimeku_core::Config::load(&self.dir).unwrap();
        PgPool::connect(&cfg.database_url()).await.unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let url = self.admin_url.clone();
        let (name, v0) = (self.name.clone(), self.v0_name.clone());
        let _ = std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            rt.block_on(async {
                let Ok(admin) = PgPool::connect(&url).await else {
                    return;
                };
                for sql in [
                    format!("DROP DATABASE IF EXISTS {name} WITH (FORCE)"),
                    format!("DROP DATABASE IF EXISTS {v0} WITH (FORCE)"),
                    format!("DROP ROLE IF EXISTS {name}"),
                ] {
                    let _ = sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&admin).await;
                }
                admin.close().await;
            });
        })
        .join();
    }
}

fn report(o: &Output) -> Value {
    assert!(o.status.success(), "{}", text(o));
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", text(o)))
}

fn imported(r: &Value, entity: &str) -> u64 {
    r["entities"][entity]["imported"]
        .as_u64()
        .unwrap_or_else(|| panic!("sin {entity}: {r}"))
}

async fn count(pool: &PgPool, table: &str) -> i64 {
    sqlx::query_scalar(sqlx::AssertSqlSafe(format!("SELECT count(*) FROM {table}")))
        .fetch_one(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn migrate_from_v0_end_to_end() {
    let Some(admin_url) = std::env::var("KIMEKU_TEST_DATABASE_URL").ok() else {
        return;
    };
    let env = Env::new(admin_url);
    env.setup();
    env.create_v0().await;
    let pool = env.pool().await;
    let data_files = env.dir.join("data/files");

    // ── --dry-run: informa y no guarda nada ──
    let r = report(&env.migrate(&["--dry-run"]));
    assert_eq!(r["dryRun"], true);
    assert_eq!(imported(&r, "processes"), 5);
    assert_eq!(count(&pool, "processes").await, 0);
    assert_eq!(count(&pool, "users").await, 1);
    assert_eq!(r["filesCopied"], 0);
    assert!(!data_files.exists() || std::fs::read_dir(&data_files).unwrap().next().is_none());

    // ── Sin --yes y sin terminal: no hace nada ──
    let o = env.migrate(&[]);
    assert!(!o.status.success());
    assert!(text(&o).contains("--yes"), "{}", text(&o));

    // ── Migración real ──
    let r = report(&env.migrate(&["--yes"]));
    assert_eq!(r["dryRun"], false);
    assert_eq!(r["orgCreated"], false);
    let expected = [
        ("clients", 1),
        ("users", 4),
        ("oauth_accounts", 1),
        ("api_keys", 1),
        ("push_subscriptions", 1),
        ("areas", 1),
        ("area_members", 2),
        ("org_nodes", 3),
        ("tags", 2),
        ("processes", 5),
        ("process_areas", 1),
        ("process_clients", 1),
        ("process_tags", 1),
        ("process_code_blocks", 1),
        ("repo_bindings", 1),
        ("bitacoras", 1),
        ("bitacora_processes", 1),
        ("bitacora_versions", 1),
        ("historiales", 1),
        ("historial_steps", 2),
        ("historial_step_comments", 1),
        ("attachments", 2),
        ("process_versions", 1),
        ("flow_definitions", 2),
        ("flow_executions", 2),
        ("flow_node_executions", 1),
        ("todos", 3),
        ("todo_events", 1),
        ("todo_tags", 1),
    ];
    for (entity, n) in expected {
        assert_eq!(imported(&r, entity), n, "{entity}: {r}");
    }
    assert_eq!(r["entities"]["attachments"]["skipped"], 4);
    assert_eq!(r["skippedFiles"].as_array().unwrap().len(), 4, "{r}");
    assert_eq!(r["filesCopied"], 2);
    assert_eq!(r["mergedUsers"], json!(["Admin@Example.com"]));
    assert_eq!(r["legacyEncryptedValues"], 1);
    assert_eq!(r["encryptedPlaintextValues"], 2);
    assert_eq!(r["inactiveFlows"].as_array().unwrap().len(), 1, "{r}");

    // Sesiones de la v0: no se migran.
    assert_eq!(count(&pool, "sessions").await, 0);

    // Usuarios: 3 nuevos + el admin de setup (fusionado con el de la v0).
    assert_eq!(count(&pool, "users").await, 4);
    let setup_admin: String =
        sqlx::query_scalar("SELECT id FROM users WHERE email = 'admin@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    let comment_author: Option<String> =
        sqlx::query_scalar("SELECT author_id FROM historial_step_comments WHERE id = 'hc_1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(comment_author.as_deref(), Some(setup_admin.as_str()));
    let (role, client): (String, Option<String>) =
        sqlx::query_as("SELECT role, client_id FROM users WHERE id = 'u_cli'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        (role.as_str(), client.as_deref()),
        ("CLIENT", Some("c_acme"))
    );
    let (role, disabled): (String, bool) =
        sqlx::query_as("SELECT role, disabled_at IS NOT NULL FROM users WHERE id = 'u_huerfano'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((role.as_str(), disabled), ("VIEWER", true));

    // Contraseña bcrypt de la v0: se verifica y el servidor permite iniciar sesión.
    let hash: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = 'u_ana'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(
        kimeku_core::password::verify_password(ANA_PASSWORD, &hash),
        kimeku_core::password::Verification::OkNeedsRehash
    );
    let mut cfg = kimeku_core::Config::load(&env.dir).unwrap();
    cfg.disable_scheduler = true;
    let state = kimeku_server::AppState::new(pool.clone(), cfg).unwrap();
    let app = kimeku_server::app(state);
    let login = |password: &'static str| {
        Request::post("/api/auth/login")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(
                json!({ "email": "ana@example.com", "password": password }).to_string(),
            ))
            .unwrap()
    };
    let resp = app.clone().oneshot(login(ANA_PASSWORD)).await.unwrap();
    assert_eq!(resp.status(), 200);
    let resp = app
        .clone()
        .oneshot(login("incorrecta-123456"))
        .await
        .unwrap();
    assert_eq!(resp.status(), 401);
    let rehashed: String = sqlx::query_scalar("SELECT password_hash FROM users WHERE id = 'u_ana'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(rehashed.starts_with("$argon2id$"), "{rehashed}");

    // API key `dia_` de la v0 (bcrypt): verifica, con los scopes conocidos.
    let p = kimeku_server::auth::api_key::verify(&pool, V0_KEY)
        .await
        .unwrap()
        .expect("la clave de la v0 debe verificar");
    assert_eq!(p.user_id, "u_ana");
    assert!(
        kimeku_server::auth::api_key::verify(&pool, "dia_AbC-_x_otra")
            .await
            .unwrap()
            .is_none()
    );
    let scopes: Vec<String> = sqlx::query_scalar("SELECT scopes FROM api_keys WHERE id = 'k_1'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(scopes, ["read:processes"]);

    // Jerarquía y orden de procesos y organigrama.
    let tree: Vec<(String, Option<String>, i32)> =
        sqlx::query_as("SELECT id, parent_id, position FROM processes ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let expected_tree = [
        ("p_a", Some("p_root"), 1),
        ("p_a1", Some("p_a"), 0),
        ("p_b", Some("p_root"), 2),
        ("p_other", None, 1),
        ("p_root", None, 0),
    ];
    let got: Vec<(&str, Option<&str>, i32)> = tree
        .iter()
        .map(|(a, b, c)| (a.as_str(), b.as_deref(), *c))
        .collect();
    assert_eq!(got, expected_tree);
    let children: Vec<String> =
        sqlx::query_scalar("SELECT id FROM org_nodes WHERE parent_id = 'o_root' ORDER BY position")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(children, ["o_a", "o_b"]);
    let steps: Vec<String> = sqlx::query_scalar(
        "SELECT process_id FROM historial_steps WHERE historial_id = 'h_1' ORDER BY position",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(steps, ["p_a", "p_b"]);
    let parent: Option<String> =
        sqlx::query_scalar("SELECT parent_todo_id FROM todos WHERE id = 'td_occ'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(parent.as_deref(), Some("td_parent"));
    let visible: bool =
        sqlx::query_scalar("SELECT visible_to_client FROM todos WHERE id = 'td_vis'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!visible);
    let color: String = sqlx::query_scalar("SELECT color FROM tags WHERE id = 't_bad'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(color, "#c2664a");

    // Versiones con el formato de instantánea de la 0.2.
    let data: Value = sqlx::query_scalar(
        "SELECT data FROM process_versions WHERE process_id = 'p_root' AND version = 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(data["title"], "Despliegue (v1)");
    assert_eq!(data["areaIds"], json!(["a_ops"]));
    assert_eq!(data["tagIds"], json!(["t_red"]));
    assert_eq!(data["codeBlocks"][0]["code"], "select 0;");
    assert_eq!(data["attachmentFileIds"].as_array().unwrap().len(), 1);

    // Archivos: copiados con su SHA-256 y tipo detectado; lo demás omitido.
    let files: Vec<(String, String, Vec<u8>, i64)> = sqlx::query_as(
        "SELECT storage_key, mime_type, sha256, size_bytes FROM files ORDER BY mime_type",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0].1, "image/png");
    assert_eq!(files[1].1, "text/markdown");
    for (key, _, sha, size) in &files {
        assert!(
            kimeku_server::domain::files::valid_storage_key(key),
            "{key}"
        );
        let content = std::fs::read(data_files.join(key)).unwrap();
        assert_eq!(content.len() as i64, *size);
        assert_eq!(&kimeku_core::crypto::sha256(&content)[..], &sha[..]);
    }
    assert!(files.iter().any(|f| f.0.starts_with("2026/01/")));
    let skipped = r["skippedFiles"].to_string();
    for frag in ["no-existe.pdf", "enlace.txt", "etc/passwd", "virus.txt"] {
        assert!(skipped.contains(frag), "{frag}: {skipped}");
    }

    // Secretos: enc:v1 se conserva; lo que estaba en claro queda cifrado.
    let (access, refresh): (String, String) = sqlx::query_as(
        "SELECT access_token_enc, refresh_token_enc FROM oauth_accounts WHERE id = 'acc_gh'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(access.starts_with("enc:v1:"));
    assert!(refresh.starts_with("enc:v2:"));
    let secret: String =
        sqlx::query_scalar("SELECT webhook_secret_enc FROM repo_bindings WHERE id = 'rb_1'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(secret.starts_with("enc:v2:"));

    // Flows: tipos de nodo convertidos; el inválido queda inactivo.
    let (nodes, active, triggers): (Value, bool, Value) =
        sqlx::query_as("SELECT nodes, active, triggers FROM flow_definitions WHERE id = 'f_ok'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(active);
    let types: Vec<&str> = nodes
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        ["start", "human_task", "http_request", "note", "note", "end"]
    );
    assert!(
        nodes[2]["data"]["headers"]["Authorization"]["enc"]
            .as_str()
            .unwrap()
            .starts_with("enc:v2:")
    );
    assert!(
        nodes[3]["data"]["text"]
            .as_str()
            .unwrap()
            .contains("echo hola")
    );
    assert!(!nodes.to_string().contains("tok-v0"));
    assert!(!triggers.to_string().contains("tok-v0"));
    let active: bool = sqlx::query_scalar("SELECT active FROM flow_definitions WHERE id = 'f_bad'")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert!(!active);
    let status: String =
        sqlx::query_scalar("SELECT status FROM flow_executions WHERE id = 'fe_pending'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "CANCELLED");

    // Trazabilidad: un resumen por tipo de entidad.
    let migrated: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM activity_log WHERE action = 'migrated' AND actor_kind = 'system'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(migrated as usize, expected.len());

    // Una segunda ejecución se niega: el destino ya tiene datos.
    let o = env.migrate(&["--yes"]);
    assert!(!o.status.success());
    assert!(text(&o).contains("ya tiene datos"), "{}", text(&o));
    pool.close().await;
}

#[tokio::test]
async fn migrate_from_v0_rejects_non_v0_source() {
    let Some(admin_url) = std::env::var("KIMEKU_TEST_DATABASE_URL").ok() else {
        return;
    };
    let env = Env::new(admin_url.clone());
    env.setup();
    // La base de la 0.2 no tiene tablas "User"/"Process".
    let cfg = kimeku_core::Config::load(&env.dir).unwrap();
    let o = kimeku(
        &env.dir,
        &[
            "migrate-from-v0",
            "--from",
            &cfg.database_url(),
            "--dry-run",
        ],
    );
    assert!(!o.status.success());
    assert!(
        text(&o).contains("no parece de Kimeku v0.1.x"),
        "{}",
        text(&o)
    );
}
