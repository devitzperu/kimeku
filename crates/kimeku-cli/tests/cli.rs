//! Tests de integración del binario `kimeku` contra un PostgreSQL real.
//!
//! Requieren `KIMEKU_TEST_DATABASE_URL` (superusuario, p. ej.
//! `postgresql://postgres@127.0.0.1:5433/postgres`); sin ella, los tests de BD se omiten.
//! Cada test usa su propio rol y base de datos y los elimina al terminar.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

use sqlx::PgPool;

static COUNTER: AtomicU32 = AtomicU32::new(0);

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_kimeku")
}

fn admin_url() -> Option<String> {
    std::env::var("KIMEKU_TEST_DATABASE_URL").ok()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Ejecuta `kimeku` con un entorno limpio de variables KIMEKU_*.
fn kimeku(dir: &Path, args: &[&str], stdin: Option<&str>, extra_env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(bin());
    cmd.arg("--dir").arg(dir).args(args);
    for (k, _) in std::env::vars() {
        if k.starts_with("KIMEKU_") {
            cmd.env_remove(k);
        }
    }
    cmd.env("NO_COLOR", "1");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    });
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().unwrap();
    if let Some(input) = stdin {
        use std::io::Write;
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
    }
    child.wait_with_output().unwrap()
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

/// Instalación de prueba: directorio temporal + nombre único de rol/base.
struct Install {
    _tmp: tempfile::TempDir,
    dir: PathBuf,
    name: String,
    admin_url: String,
    port: u16,
}

impl Install {
    fn new(admin_url: String) -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("kimeku");
        let name = format!(
            "kmkt_{}_{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::SeqCst),
            jiff::Timestamp::now().as_millisecond() % 1_000_000_000
        );
        Self {
            _tmp: tmp,
            dir,
            name,
            admin_url,
            port: free_port(),
        }
    }

    fn run(&self, args: &[&str]) -> Output {
        kimeku(&self.dir, args, None, &[])
    }

    fn setup(&self, extra: &[&str]) -> Output {
        let port = self.port.to_string();
        let mut args = vec![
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
        ];
        args.extend_from_slice(extra);
        self.run(&args)
    }

    async fn app_pool(&self) -> PgPool {
        let cfg = kimeku_core::Config::load(&self.dir).unwrap();
        PgPool::connect(&cfg.database_url()).await.unwrap()
    }
}

impl Drop for Install {
    /// Limpieza también cuando un test falla (en otro hilo con su propio runtime).
    fn drop(&mut self) {
        let url = self.admin_url.clone();
        let name = self.name.clone();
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

fn mode(p: &Path) -> u32 {
    std::fs::metadata(p).unwrap().permissions().mode() & 0o777
}

#[test]
fn help_works_for_every_command() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        vec!["--help"],
        vec!["help", "setup"],
        vec!["setup", "-h"],
        vec!["setup", "--help"],
        vec!["help", "db", "backup"],
        vec!["db", "restore", "--help"],
        vec!["secrets", "rotate", "-h"],
        vec!["apikey", "create", "--help"],
        vec!["user", "reset-password", "-h"],
        vec!["vapid", "generate", "-h"],
        vec!["service", "install", "-h"],
        vec!["help", "doctor"],
        vec!["migrate-from-v0", "--help"],
    ] {
        let o = kimeku(dir.path(), &args, None, &[]);
        assert!(o.status.success(), "{args:?}: {}", text(&o));
        assert!(
            text(&o).contains("Usage") || text(&o).contains("Uso"),
            "{args:?}"
        );
    }
    let o = kimeku(dir.path(), &["help", "setup"], None, &[]);
    assert!(text(&o).contains("--admin-url"));
}

/// `--public-url` local con puerto y sin `--port`: se escucha en ese puerto. Si luego no
/// coinciden, `doctor` lo avisa.
#[test]
fn loopback_public_url_sets_listen_port_and_doctor_warns() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("k");
    let o = kimeku(
        &dir,
        &["init", "--public-url", "http://127.0.0.1:3917"],
        None,
        &[],
    );
    assert!(o.status.success(), "{}", text(&o));
    let cfg = kimeku_core::Config::load(&dir).unwrap();
    assert_eq!(cfg.port, 3917);
    assert_eq!(cfg.public_url, "http://127.0.0.1:3917");

    // --port explícito gana.
    let dir2 = tmp.path().join("k2");
    let o = kimeku(
        &dir2,
        &[
            "init",
            "--public-url",
            "http://localhost:3917",
            "--port",
            "4100",
        ],
        None,
        &[],
    );
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(kimeku_core::Config::load(&dir2).unwrap().port, 4100);
    let o = kimeku(&dir2, &["doctor"], None, &[]);
    assert!(
        text(&o).contains("usa el puerto 3917 pero el servidor escucha en el 4100"),
        "{}",
        text(&o)
    );
}

#[test]
fn openapi_without_database() {
    let dir = tempfile::tempdir().unwrap();
    let o = kimeku(dir.path(), &["openapi"], None, &[]);
    assert!(o.status.success(), "{}", text(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(v["paths"].get("/api/healthz").is_some());
    assert_eq!(v["info"]["version"], kimeku_core::VERSION);
}

#[tokio::test]
async fn setup_yes_full_flow_is_idempotent() {
    let Some(url) = admin_url() else { return };
    let inst = Install::new(url);

    let o = inst.setup(&[]);
    let out = text(&o);
    assert!(o.status.success(), "{out}");
    assert!(out.contains("administrador creado: admin@example.com"));
    assert!(out.contains("se muestra UNA sola vez"));
    assert!(
        !out.contains("postgres@"),
        "nunca mostrar la URL de administrador"
    );
    let secrets = inst.dir.join("secrets.env");
    assert_eq!(mode(&secrets), 0o600);
    let content = std::fs::read_to_string(&secrets).unwrap();
    assert!(content.contains("KIMEKU_DB_PASSWORD="));
    assert!(content.contains("KIMEKU_SESSION_KEYS=s1:"));
    assert!(content.contains("KIMEKU_ENCRYPTION_KEYS=e1:"));
    assert!(
        !content.contains("postgres@"),
        "la URL de administrador no se guarda"
    );
    let cfg = kimeku_core::Config::load(&inst.dir).unwrap();
    assert_eq!(cfg.db_password.as_deref().unwrap().len(), 64);
    assert_eq!(cfg.port, inst.port);

    // El rol creado no tiene privilegios elevados.
    let admin = PgPool::connect(&inst.admin_url).await.unwrap();
    let (sup, cr, cdb): (bool, bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolcreaterole, rolcreatedb FROM pg_roles WHERE rolname = $1",
    )
    .bind(&inst.name)
    .fetch_one(&admin)
    .await
    .unwrap();
    assert!(!sup && !cr && !cdb);
    admin.close().await;

    // Re-ejecutar: valida y reporta sin romper nada.
    let before = std::fs::read_to_string(&secrets).unwrap();
    let o = inst.setup(&[]);
    let out = text(&o);
    assert!(o.status.success(), "{out}");
    assert!(out.contains("ya existe un administrador"));
    assert!(out.contains("secretos ya configurados"));
    assert_eq!(before, std::fs::read_to_string(&secrets).unwrap());

    // Opciones que contradicen kimeku.toml: se detiene.
    let o = inst.run(&["setup", "--yes", "--port", "1"]);
    assert!(!o.status.success());
    assert!(text(&o).contains("no coinciden"));

    // db check / migrate / status
    let o = inst.run(&["db", "check"]);
    assert!(o.status.success(), "{}", text(&o));
    let o = inst.run(&["db", "migrate"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("esquema al día"));
    let o = inst.run(&["--json", "db", "status"]);
    let st: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(st.as_array().unwrap().iter().all(|m| m["applied"] == true));

    // doctor --json sin errores
    let o = inst.run(&["--json", "doctor"]);
    assert!(o.status.success(), "{}", text(&o));
    let rep: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(rep["errors"], 0);

    // config: secretos ocultos
    let o = inst.run(&["--json", "config"]);
    let cfg_json = String::from_utf8_lossy(&o.stdout).to_string();
    assert!(!cfg_json.contains(cfg.db_password.as_deref().unwrap()));
    let session = cfg.session_keyring().unwrap()[0].1.clone();
    assert!(!cfg_json.contains(&session[..16]));

    // apikey create (usuario) → se guarda solo el hash
    let o = inst.run(&[
        "--json",
        "apikey",
        "create",
        "--user",
        "admin@example.com",
        "--name",
        "ci",
        "--scopes",
        "read:processes,write:bitacora",
        "--expires",
        "30d",
    ]);
    assert!(o.status.success(), "{}", text(&o));
    let k: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let key = k["key"].as_str().unwrap();
    assert!(key.starts_with("kmk_") && key.len() == 4 + 8 + 1 + 128);
    let pool = inst.app_pool().await;
    let (hash, algo, scopes, has_exp): (String, String, Vec<String>, bool) = sqlx::query_as(
        "SELECT key_hash, hash_algo, scopes, expires_at > now() + interval '29 days' FROM api_keys WHERE prefix = $1",
    )
    .bind(k["prefix"].as_str().unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(hash, kimeku_core::crypto::sha256_hex(key.as_bytes()));
    assert_eq!(algo, "sha256");
    assert_eq!(scopes, vec!["read:processes", "write:bitacora"]);
    assert!(has_exp);

    // scope inválido / admin para un no-ADMIN
    let o = inst.run(&[
        "apikey",
        "create",
        "--user",
        "admin@example.com",
        "--name",
        "x",
        "--scopes",
        "nope",
    ]);
    assert!(!o.status.success());

    // cuenta de servicio
    let o = inst.run(&[
        "--json",
        "apikey",
        "create",
        "--service",
        "erp",
        "--name",
        "erp",
        "--scopes",
        "read:processes",
    ]);
    assert!(o.status.success(), "{}", text(&o));
    let (role, is_service, pw): (String, bool, Option<String>) = sqlx::query_as(
        "SELECT role, is_service, password_hash FROM users WHERE email = 'erp@service.kimeku.invalid'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!((role.as_str(), is_service, pw), ("EDITOR", true, None));
    let o = inst.run(&[
        "apikey",
        "create",
        "--service",
        "erp",
        "--name",
        "erp2",
        "--scopes",
        "admin",
    ]);
    assert!(!o.status.success(), "admin requiere rol ADMIN");

    // revocar
    let prefix = k["prefix"].as_str().unwrap();
    let o = inst.run(&["apikey", "revoke", prefix]);
    assert!(o.status.success(), "{}", text(&o));
    let o = inst.run(&["apikey", "revoke", prefix]);
    assert!(!o.status.success());

    // user create / set-role / reset-password
    let o = kimeku(
        &inst.dir,
        &[
            "user",
            "create",
            "--email",
            "Ana@Example.com",
            "--name",
            "Ana",
            "--role",
            "editor",
            "--password-stdin",
        ],
        Some("una-clave-larga-1\n"),
        &[],
    );
    assert!(o.status.success(), "{}", text(&o));
    let o = kimeku(
        &inst.dir,
        &[
            "user",
            "create",
            "--email",
            "corta@example.com",
            "--name",
            "C",
            "--password-stdin",
        ],
        Some("corta\n"),
        &[],
    );
    assert!(!o.status.success(), "contraseña corta");
    let o = inst.run(&["user", "set-role", "admin@example.com", "VIEWER"]);
    assert!(!o.status.success(), "no se puede quitar el último ADMIN");
    assert!(text(&o).contains("último ADMIN"));
    let hash: String =
        sqlx::query_scalar("SELECT password_hash FROM users WHERE email = 'ana@example.com'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        kimeku_core::password::verify_password("una-clave-larga-1", &hash),
        kimeku_core::password::Verification::Ok
    );
    // sesión activa que debe cerrarse al restablecer la contraseña
    let uid: String = sqlx::query_scalar("SELECT id FROM users WHERE email = 'ana@example.com'")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO sessions (user_id, token_hash, csrf_token, expires_at) VALUES ($1, $2, 'x', now() + interval '1 day')",
    )
    .bind(&uid)
    .bind(vec![1u8, 2, 3])
    .execute(&pool)
    .await
    .unwrap();
    let o = kimeku(
        &inst.dir,
        &[
            "user",
            "reset-password",
            "ana@example.com",
            "--password-stdin",
        ],
        Some("otra-clave-larga-2\n"),
        &[],
    );
    assert!(o.status.success(), "{}", text(&o));
    let open: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM sessions WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(&uid)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(open, 0);
    let o = inst.run(&["user", "set-role", "ana@example.com", "ADMIN"]);
    assert!(o.status.success());
    let o = inst.run(&["user", "set-role", "admin@example.com", "VIEWER"]);
    assert!(o.status.success(), "{}", text(&o));
    // Trazabilidad
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM activity_log WHERE actor_kind = 'system'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(n >= 6, "activity_log: {n}");

    // Setup con un admin existente y --add-admin crea otro
    let o = inst.run(&[
        "setup",
        "--yes",
        "--add-admin",
        "--admin-email",
        "otro@example.com",
    ]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("administrador creado: otro@example.com"));

    pool.close().await;
}

#[tokio::test]
async fn setup_refuses_on_preflight_errors() {
    let Some(url) = admin_url() else { return };
    let inst = Install::new(url);
    // Rol y base creados a mano SIN permiso CREATE (la base pertenece a postgres).
    let admin = PgPool::connect(&inst.admin_url).await.unwrap();
    let pw = "0123456789abcdef0123456789abcdef";
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE ROLE {} LOGIN PASSWORD '{pw}'",
        inst.name
    )))
    .execute(&admin)
    .await
    .unwrap();
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE DATABASE {} ENCODING 'UTF8' TEMPLATE template0",
        inst.name
    )))
    .execute(&admin)
    .await
    .unwrap();
    admin.close().await;

    std::fs::create_dir_all(&inst.dir).unwrap();
    let host_port = url::Url::parse(&inst.admin_url).unwrap();
    std::fs::write(
        inst.dir.join("kimeku.toml"),
        format!(
            "port = {}\ndb_host = \"{}\"\ndb_port = {}\ndb_user = \"{}\"\ndb_name = \"{}\"\n",
            inst.port,
            host_port.host_str().unwrap(),
            host_port.port().unwrap_or(5432),
            inst.name,
            inst.name
        ),
    )
    .unwrap();
    let secrets = inst.dir.join("secrets.env");
    std::fs::write(&secrets, format!("KIMEKU_DB_PASSWORD={pw}\n")).unwrap();

    // Permisos inseguros: se detiene antes de todo.
    std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o644)).unwrap();
    let o = inst.run(&["setup", "--yes", "--admin-email", "a@example.com"]);
    assert!(!o.status.success());
    assert!(text(&o).contains("chmod 600"), "{}", text(&o));
    let o = inst.run(&["start"]);
    assert!(!o.status.success());
    std::fs::set_permissions(&secrets, std::fs::Permissions::from_mode(0o600)).unwrap();

    let o = inst.run(&["setup", "--yes", "--admin-email", "a@example.com"]);
    let out = text(&o);
    assert!(!o.status.success(), "{out}");
    assert!(out.contains("✖ privileges"), "{out}");
    assert!(out.contains("instalación detenida"), "{out}");
    assert!(
        !out.contains("[5/8]"),
        "no debe continuar tras el preflight: {out}"
    );

    // No se aplicó nada.
    let cfg = kimeku_core::Config::load(&inst.dir).unwrap();
    let pool = PgPool::connect(&cfg.database_url()).await.unwrap();
    let migrated: bool =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert!(!migrated);
    pool.close().await;
    // db check también falla con código ≠ 0
    let o = inst.run(&["db", "check"]);
    assert!(!o.status.success());
    // y db migrate se niega
    let o = inst.run(&["db", "migrate"]);
    assert!(!o.status.success());
}

#[tokio::test]
async fn setup_without_credentials_stops() {
    let Some(url) = admin_url() else { return };
    let inst = Install::new(url);
    let port = inst.port.to_string();
    let o = inst.run(&[
        "setup",
        "--yes",
        "--port",
        &port,
        "--admin-email",
        "a@example.com",
    ]);
    assert!(!o.status.success());
    assert!(text(&o).contains("no hay credenciales de PostgreSQL"));
    // Un superusuario inaccesible: se detiene sin crear nada.
    let o = inst.run(&[
        "setup",
        "--yes",
        "--admin-url",
        "postgresql://postgres@127.0.0.1:1/postgres",
    ]);
    assert!(!o.status.success());
    assert!(!text(&o).contains("rol "), "{}", text(&o));
}

#[tokio::test]
async fn init_db_create_and_migrate() {
    let Some(url) = admin_url() else { return };
    let inst = Install::new(url);
    let u = url::Url::parse(&inst.admin_url).unwrap();
    let port = u.port().unwrap_or(5432).to_string();
    let o = inst.run(&[
        "init",
        "--db-user",
        &inst.name,
        "--db-name",
        &inst.name,
        "--db-host",
        u.host_str().unwrap(),
        "--db-port",
        &port,
    ]);
    assert!(o.status.success(), "{}", text(&o));
    let o = kimeku(
        &inst.dir,
        &["db", "create"],
        None,
        &[("KIMEKU_SETUP_ADMIN_URL", &inst.admin_url)],
    );
    assert!(o.status.success(), "{}", text(&o));
    // Segunda vez: el rol y la base ya existen y la contraseña está en secrets.env
    let o = kimeku(
        &inst.dir,
        &["db", "create"],
        None,
        &[("KIMEKU_SETUP_ADMIN_URL", &inst.admin_url)],
    );
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("ya existe"));
    let o = inst.run(&["--json", "db", "status"]);
    let st: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(st.as_array().unwrap().iter().all(|m| m["applied"] == false));
    let o = inst.run(&["db", "migrate"]);
    assert!(o.status.success(), "{}", text(&o));
    let o = inst.run(&["--json", "db", "status"]);
    let st: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert!(st.as_array().unwrap().iter().all(|m| m["applied"] == true));
    // Sin organización: apikey/user avisan de ejecutar setup
    let o = inst.run(&["user", "list"]);
    assert!(o.status.success());
    let o = kimeku(
        &inst.dir,
        &[
            "user",
            "create",
            "--email",
            "a@example.com",
            "--name",
            "A",
            "--password-stdin",
        ],
        Some("una-clave-larga\n"),
        &[],
    );
    assert!(!o.status.success());
    assert!(text(&o).contains("kimeku setup"));
}

#[tokio::test]
async fn secrets_rotation_and_reencrypt() {
    let Some(url) = admin_url() else { return };
    let inst = Install::new(url);
    assert!(inst.setup(&[]).status.success());
    let secrets = inst.dir.join("secrets.env");

    // Token cifrado con la clave e1
    let cfg = kimeku_core::Config::load(&inst.dir).unwrap();
    let ring1 = cfg.keyring().unwrap();
    let pool = inst.app_pool().await;
    let uid: String = sqlx::query_scalar("SELECT id FROM users LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();
    sqlx::query(
        "INSERT INTO oauth_accounts (user_id, provider, provider_account_id, access_token_enc, refresh_token_enc)
         VALUES ($1, 'github', '42', $2, NULL)",
    )
    .bind(&uid)
    .bind(ring1.encrypt("gho_token_secreto").unwrap())
    .execute(&pool)
    .await
    .unwrap();

    // Sesiones: gracia con máximo 3 claves; --force deja solo la nueva
    for _ in 0..3 {
        let o = inst.run(&["secrets", "rotate", "session"]);
        assert!(o.status.success(), "{}", text(&o));
    }
    let ring = kimeku_core::Config::load(&inst.dir)
        .unwrap()
        .session_keyring()
        .unwrap();
    assert_eq!(
        ring.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>(),
        vec!["s4", "s3", "s2"]
    );
    let o = inst.run(&["secrets", "rotate", "session", "--force"]);
    assert!(o.status.success());
    let ring = kimeku_core::Config::load(&inst.dir)
        .unwrap()
        .session_keyring()
        .unwrap();
    assert_eq!(ring.len(), 1);
    assert_eq!(ring[0].0, "s5");
    assert_eq!(mode(&secrets), 0o600);

    // Cifrado: rotar agrega e2; --force se rechaza
    let o = inst.run(&["secrets", "rotate", "encryption", "--force"]);
    assert!(!o.status.success());
    let o = inst.run(&["secrets", "rotate", "encryption"]);
    assert!(o.status.success(), "{}", text(&o));
    let cfg = kimeku_core::Config::load(&inst.dir).unwrap();
    assert_eq!(cfg.keyring().unwrap().active_kid(), Some("e2"));
    // doctor avisa que hay datos con la clave anterior
    let o = inst.run(&["--json", "doctor"]);
    assert!(String::from_utf8_lossy(&o.stdout).contains("reencrypt"));

    let o = inst.run(&["secrets", "reencrypt"]);
    assert!(o.status.success(), "{}", text(&o));
    assert!(text(&o).contains("1 de 1"), "{}", text(&o));
    let cfg = kimeku_core::Config::load(&inst.dir).unwrap();
    let ring = cfg.keyring().unwrap();
    assert_eq!(
        kimeku_core::config::parse_keyring(cfg.encryption_keys.as_deref().unwrap())
            .unwrap()
            .len(),
        1,
        "las claves viejas se retiran"
    );
    let stored: String = sqlx::query_scalar(
        "SELECT access_token_enc FROM oauth_accounts WHERE provider_account_id = '42'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(stored.starts_with("enc:v2:e2:"));
    assert_eq!(&*ring.decrypt(&stored).unwrap(), "gho_token_secreto");
    // Con la clave e1 sola ya no se puede leer: prueba de que se recifró.
    assert!(ring1.decrypt(&stored).is_err());

    // Base de datos: contraseña nueva aplicada y utilizable
    let old_pw = cfg.db_password.clone().unwrap();
    let admin = PgPool::connect(&inst.admin_url).await.unwrap();
    let verifier = |admin: PgPool, name: String| async move {
        sqlx::query_scalar::<_, String>("SELECT rolpassword FROM pg_authid WHERE rolname = $1")
            .bind(name)
            .fetch_one(&admin)
            .await
            .unwrap()
    };
    let v_before = verifier(admin.clone(), inst.name.clone()).await;
    assert!(
        v_before.starts_with("SCRAM-SHA-256$4096:"),
        "se guarda solo el verificador SCRAM"
    );
    let o = inst.run(&["secrets", "rotate", "database"]);
    assert!(o.status.success(), "{}", text(&o));
    let cfg = kimeku_core::Config::load(&inst.dir).unwrap();
    assert_ne!(cfg.db_password.as_deref().unwrap(), old_pw);
    assert!(inst.run(&["db", "check"]).status.success());
    // (los servidores de test usan `trust`: se comprueba el verificador guardado)
    let v_after = verifier(admin.clone(), inst.name.clone()).await;
    assert_ne!(v_before, v_after, "la contraseña cambió en el servidor");
    admin.close().await;

    // Copias de seguridad 0600
    let baks: Vec<PathBuf> = std::fs::read_dir(&inst.dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.to_string_lossy().contains("secrets.env.bak-"))
        .collect();
    assert!(baks.len() >= 6, "{baks:?}");
    assert!(baks.iter().all(|b| mode(b) == 0o600));

    // Variable de entorno con prioridad: no se rota el archivo
    let o = kimeku(
        &inst.dir,
        &["secrets", "rotate", "session"],
        None,
        &[("KIMEKU_SESSION_KEYS", "s9:x")],
    );
    assert!(!o.status.success());

    // list nunca muestra valores
    let o = inst.run(&["secrets", "list"]);
    let out = text(&o);
    assert!(!out.contains(cfg.db_password.as_deref().unwrap()));
    assert!(!out.contains(&cfg.session_keyring().unwrap()[0].1[..16]));

    // VAPID
    let o = inst.run(&["vapid", "generate", "--subject", "mailto:admin@example.com"]);
    assert!(o.status.success(), "{}", text(&o));
    let o = inst.run(&["vapid", "generate", "--subject", "mailto:admin@example.com"]);
    assert!(!o.status.success(), "no sobrescribe sin --force");
    let o = inst.run(&["vapid", "generate", "--force"]);
    assert!(o.status.success(), "{}", text(&o));
    let cfg = kimeku_core::Config::load(&inst.dir).unwrap();
    assert_eq!(
        cfg.vapid_subject.as_deref(),
        Some("mailto:admin@example.com")
    );
    assert!(cfg.vapid_private_key.is_some());

    pool.close().await;
}

/// `db backup` pasa la contraseña por PGPASSWORD (nunca en la línea de comandos)
/// y exige un pg_dump con versión >= la del servidor. Se usa un pg_dump simulado.
#[tokio::test]
async fn backup_passes_password_via_env_and_checks_version() {
    let Some(url) = admin_url() else { return };
    let inst = Install::new(url);
    assert!(inst.setup(&[]).status.success());
    let fake = tempfile::tempdir().unwrap();
    let log = fake.path().join("log");
    let script = fake.path().join("pg_dump");
    let write_script = |version: &str| {
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'pg_dump (PostgreSQL) {version}'; exit 0; fi\n\
                 echo \"ARGS: $*\" > {log}\necho \"PGPASSWORD=$PGPASSWORD\" >> {log}\n\
                 while [ $# -gt 0 ]; do if [ \"$1\" = \"--file\" ]; then shift; echo dump > \"$1\"; fi; shift; done\n",
                log = log.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    let path = format!(
        "{}:{}",
        fake.path().display(),
        std::env::var("PATH").unwrap()
    );
    let out = inst.dir.join("b.dump");

    write_script("16.6");
    let o = kimeku(
        &inst.dir,
        &["db", "backup", "-o", out.to_str().unwrap()],
        None,
        &[("PATH", &path)],
    );
    assert!(!o.status.success());
    assert!(text(&o).contains("versión 16"), "{}", text(&o));
    assert!(!out.exists());

    write_script("99.0");
    let o = kimeku(
        &inst.dir,
        &["db", "backup", "-o", out.to_str().unwrap()],
        None,
        &[("PATH", &path)],
    );
    assert!(o.status.success(), "{}", text(&o));
    assert_eq!(mode(&out), 0o600);
    let logged = std::fs::read_to_string(&log).unwrap();
    let pw = kimeku_core::Config::load(&inst.dir)
        .unwrap()
        .db_password
        .unwrap();
    let args_line = logged.lines().next().unwrap();
    assert!(args_line.contains("--format=custom"));
    assert!(
        !args_line.contains(&pw),
        "la contraseña no va en los argumentos"
    );
    assert!(logged.contains(&format!("PGPASSWORD={pw}")));
    // No sobrescribe un respaldo existente
    let o = kimeku(
        &inst.dir,
        &["db", "backup", "-o", out.to_str().unwrap()],
        None,
        &[("PATH", &path)],
    );
    assert!(!o.status.success());
    // restore sin --yes y sin terminal: se niega (se valida con pg_restore simulado)
    let restore = fake.path().join("pg_restore");
    std::fs::write(&restore, "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then echo 'pg_restore (PostgreSQL) 99.0'; fi\nexit 0\n").unwrap();
    std::fs::set_permissions(&restore, std::fs::Permissions::from_mode(0o755)).unwrap();
    let o = kimeku(
        &inst.dir,
        &["db", "restore", out.to_str().unwrap()],
        None,
        &[("PATH", &path)],
    );
    assert!(!o.status.success());
    assert!(text(&o).contains("--yes"), "{}", text(&o));
}
