//! Utilidades para tests de integración (BD real).
//!
//! Variable `KIMEKU_TEST_DATABASE_URL`: URL de un servidor PostgreSQL ≥ 18 con un usuario
//! que pueda crear bases de datos (p. ej. `postgresql://postgres@127.0.0.1:5433/postgres`).
//! Cada test crea su propia base aislada y aplica las migraciones; al soltar el
//! [`TestCtx`] se borra (`DROP DATABASE ... WITH (FORCE)`, errores ignorados).

use std::sync::atomic::{AtomicU32, Ordering};

use axum::Router;
use axum::body::Body;
use axum::http::{Request, header};
use kimeku_core::Config;
use kimeku_core::crypto::{EncryptionKey, SecretFormat, generate_secret};
use sqlx::PgPool;
use tower::ServiceExt;

use crate::AppState;

static COUNTER: AtomicU32 = AtomicU32::new(0);

/// Contexto de test: estado + app + organización creada.
pub struct TestCtx {
    pub state: AppState,
    pub app: Router,
    pub org_id: String,
    pub db_name: String,
}

/// Usuario de test con su sesión.
pub struct TestUser {
    pub id: String,
    pub cookie: String,
    pub csrf: String,
}

pub fn test_db_admin_url() -> Option<String> {
    std::env::var("KIMEKU_TEST_DATABASE_URL").ok()
}

/// Crea una base de datos nueva y aplica las migraciones. `None` si no hay servidor de test.
pub async fn setup() -> Option<TestCtx> {
    let admin_url = test_db_admin_url()?;
    let admin = PgPool::connect(&admin_url)
        .await
        .expect("conectar al servidor de test");
    let db_name = format!(
        "kimeku_test_{}_{}_{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::SeqCst),
        jiff::Timestamp::now().as_millisecond()
    );
    sqlx::query(sqlx::AssertSqlSafe(format!(
        "CREATE DATABASE {db_name} ENCODING 'UTF8'"
    )))
    .execute(&admin)
    .await
    .expect("crear base de test");
    let mut url = url::Url::parse(&admin_url).expect("url");
    url.set_path(&db_name);
    let pool = PgPool::connect(url.as_str())
        .await
        .expect("conectar a la base de test");
    kimeku_core::db::migrate(&pool).await.expect("migraciones");

    let dir = tempfile::tempdir().expect("tempdir");
    let config = Config {
        public_url: "http://localhost:3000".into(),
        data_dir: dir.keep(),
        session_keys: Some(format!("s1:{}", generate_secret(128, SecretFormat::Hex))),
        encryption_keys: Some(format!("e1:{}", EncryptionKey::generate_b64())),
        disable_scheduler: true,
        ..Default::default()
    };
    let state = AppState::new(pool.clone(), config).expect("estado");
    let org_id: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Test', 'test') RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("org");
    let app = crate::app(state.clone());
    Some(TestCtx {
        state,
        app,
        org_id,
        db_name,
    })
}

impl Drop for TestCtx {
    /// Borra la base de test. Se hace en un hilo aparte con su propio runtime de tokio:
    /// `Drop` es síncrono y suele ejecutarse dentro del runtime del test (que no se puede
    /// bloquear con `block_on`). `WITH (FORCE)` corta las conexiones que el pool del test
    /// tenga abiertas. Si varios `TestCtx` comparten la base, el primero que se suelta la
    /// borra (los tests lo hacen al final, así que no importa).
    fn drop(&mut self) {
        let Some(admin_url) = test_db_admin_url() else {
            return;
        };
        let db_name = self.db_name.clone();
        // Solo bases creadas por `setup` (nombre seguro, sin comillas).
        if !db_name.starts_with("kimeku_test_")
            || !db_name
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        {
            return;
        }
        let handle = std::thread::spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            rt.block_on(async move {
                let fut = async {
                    use sqlx::Connection;
                    let mut conn = sqlx::PgConnection::connect(&admin_url).await?;
                    sqlx::query(sqlx::AssertSqlSafe(format!(
                        "DROP DATABASE IF EXISTS {db_name} WITH (FORCE)"
                    )))
                    .execute(&mut conn)
                    .await?;
                    conn.close().await
                };
                let _ = tokio::time::timeout(std::time::Duration::from_secs(30), fut).await;
            });
        });
        let _ = handle.join();
    }
}

impl TestCtx {
    /// Crea un usuario con rol dado (para CLIENT pasa `client_id`) y una sesión.
    pub async fn user(&self, role: &str, client_id: Option<&str>) -> TestUser {
        let id: String = sqlx::query_scalar(
            "INSERT INTO users (org_id, name, email, password_hash, role, client_id)
             VALUES ($1, $2, $3, $4, $5, $6) RETURNING id",
        )
        .bind(&self.org_id)
        .bind(format!("Usuario {role}"))
        .bind(format!("{}@test.local", kimeku_core::ids::new_id()))
        .bind(kimeku_core::password::hash_password("clave-de-prueba-123").unwrap())
        .bind(role)
        .bind(client_id)
        .fetch_one(&self.state.pool)
        .await
        .expect("crear usuario");
        let (token, csrf) = crate::auth::session::create(&self.state, &id, Some("test"), None)
            .await
            .expect("sesión");
        TestUser {
            id,
            cookie: format!("{}={token}", crate::auth::SESSION_COOKIE),
            csrf,
        }
    }

    /// Crea un cliente y devuelve su id.
    pub async fn client(&self, name: &str) -> String {
        sqlx::query_scalar("INSERT INTO clients (org_id, name) VALUES ($1, $2) RETURNING id")
            .bind(&self.org_id)
            .bind(name)
            .fetch_one(&self.state.pool)
            .await
            .expect("crear cliente")
    }

    /// Envía una petición como `user` (o anónima). Incluye CSRF en métodos que modifican.
    pub async fn request(
        &self,
        method: &str,
        uri: &str,
        user: Option<&TestUser>,
        json: Option<serde_json::Value>,
    ) -> (axum::http::StatusCode, serde_json::Value) {
        let mut b = Request::builder().method(method).uri(uri);
        if let Some(u) = user {
            b = b
                .header(header::COOKIE, self.cookie_for(u))
                .header(crate::auth::CSRF_HEADER, &u.csrf);
        }
        let body = match json {
            Some(v) => {
                b = b.header(header::CONTENT_TYPE, "application/json");
                Body::from(serde_json::to_vec(&v).unwrap())
            }
            None => Body::empty(),
        };
        let resp = self
            .app
            .clone()
            .oneshot(b.body(body).unwrap())
            .await
            .unwrap();
        let status = resp.status();
        let bytes = axum::body::to_bytes(resp.into_body(), 64 * 1024 * 1024)
            .await
            .unwrap();
        let value = if bytes.is_empty() {
            serde_json::Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::String(
                String::from_utf8_lossy(&bytes).into(),
            ))
        };
        (status, value)
    }

    /// Cabecera `Cookie` del usuario con el nombre de cookie que espera la configuración de
    /// este contexto (`__Host-kimeku_session` si `public_url` es https).
    pub fn cookie_for(&self, u: &TestUser) -> String {
        let name = crate::auth::session_cookie_name(&self.state.config);
        match u.cookie.split_once('=') {
            Some((_, token)) => format!("{name}={token}"),
            None => u.cookie.clone(),
        }
    }

    /// Envía una petición ya construida (multipart, cabeceras propias, etc.).
    pub async fn raw(&self, req: Request<Body>) -> axum::response::Response {
        self.app.clone().oneshot(req).await.unwrap()
    }
}
