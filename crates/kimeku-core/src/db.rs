//! PostgreSQL: pool, migraciones embebidas y validación de requisitos.

use std::time::Duration;

use serde::Serialize;
use sqlx::PgPool;
use sqlx::postgres::PgPoolOptions;

use crate::config::{Config, PG_MIN_MAJOR, PG_RECOMMENDED_MAJOR};

/// Migraciones SQL embebidas en el binario (carpeta `migrations/` del repositorio).
pub static MIGRATOR: sqlx::migrate::Migrator = sqlx::migrate!("../../migrations");

/// Extensiones requeridas por el esquema.
pub const REQUIRED_EXTENSIONS: &[&str] = &["citext", "pg_trgm", "unaccent"];

pub async fn connect(cfg: &Config) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(cfg.db_max_connections)
        .acquire_timeout(Duration::from_secs(10))
        .connect(&cfg.database_url())
        .await
}

/// Conexión con pocos recursos para diagnósticos y comandos del CLI.
pub async fn connect_small(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(8))
        .connect(url)
        .await
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckLevel {
    Ok,
    Warn,
    Error,
}

#[derive(Debug, Clone, Serialize)]
pub struct Check {
    pub name: String,
    pub level: CheckLevel,
    pub detail: String,
    /// Qué hacer para corregirlo.
    pub hint: Option<String>,
}

impl Check {
    fn ok(name: &str, detail: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            level: CheckLevel::Ok,
            detail: detail.into(),
            hint: None,
        }
    }
    fn warn(name: &str, detail: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            level: CheckLevel::Warn,
            detail: detail.into(),
            hint: Some(hint.into()),
        }
    }
    fn error(name: &str, detail: impl Into<String>, hint: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            level: CheckLevel::Error,
            detail: detail.into(),
            hint: Some(hint.into()),
        }
    }
}

/// Resultado de validar los requisitos de la base de datos.
#[derive(Debug, Clone, Serialize)]
pub struct Preflight {
    pub checks: Vec<Check>,
}

impl Preflight {
    pub fn has_errors(&self) -> bool {
        self.checks.iter().any(|c| c.level == CheckLevel::Error)
    }
}

/// Valida que el servidor PostgreSQL cumpla los requisitos de Kimeku.
/// No modifica nada. Ante un error, la instalación/arranque NO debe continuar.
pub async fn preflight(pool: &PgPool) -> Result<Preflight, sqlx::Error> {
    let mut checks = Vec::new();

    // Versión
    let (num, full): (i32, String) =
        sqlx::query_as("SELECT current_setting('server_version_num')::int, version()")
            .fetch_one(pool)
            .await?;
    let major = (num / 10000) as u32;
    let short = full
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    if major < PG_MIN_MAJOR {
        checks.push(Check::error(
            "postgres_version",
            format!("{short}: Kimeku requiere PostgreSQL {PG_MIN_MAJOR} o superior"),
            format!("Actualiza PostgreSQL a {PG_RECOMMENDED_MAJOR} (recomendado) o al menos {PG_MIN_MAJOR}"),
        ));
    } else if major < PG_RECOMMENDED_MAJOR {
        checks.push(Check::warn(
            "postgres_version",
            format!("{short}: soportado"),
            format!("Se recomienda PostgreSQL {PG_RECOMMENDED_MAJOR}"),
        ));
    } else {
        checks.push(Check::ok("postgres_version", short));
    }

    // Codificación
    let encoding: String = sqlx::query_scalar(
        "SELECT pg_encoding_to_char(encoding) FROM pg_database WHERE datname = current_database()",
    )
    .fetch_one(pool)
    .await?;
    if encoding == "UTF8" {
        checks.push(Check::ok("encoding", "UTF8"));
    } else {
        checks.push(Check::error(
            "encoding",
            format!("la base de datos usa {encoding}"),
            "Crea la base de datos con ENCODING 'UTF8' (kimeku db create lo hace por ti)",
        ));
    }

    // Permisos: crear objetos en la base y en el esquema public
    let (can_db, can_schema): (bool, bool) = sqlx::query_as(
        "SELECT has_database_privilege(current_database(), 'CREATE'),
                has_schema_privilege('public', 'CREATE')",
    )
    .fetch_one(pool)
    .await?;
    if can_db && can_schema {
        checks.push(Check::ok("privileges", "el usuario puede crear objetos"));
    } else {
        checks.push(Check::error(
            "privileges",
            "el usuario no tiene permiso CREATE en la base de datos o en el esquema public",
            "Haz al usuario dueño de la base: ALTER DATABASE <db> OWNER TO <usuario>; (o usa kimeku db create)",
        ));
    }

    // Extensiones: disponibles en el servidor y en su versión más reciente
    for ext in REQUIRED_EXTENSIONS {
        let row: Option<(String, Option<String>)> =
            sqlx::query_as("SELECT default_version, installed_version FROM pg_available_extensions WHERE name = $1")
                .bind(ext)
                .fetch_optional(pool)
                .await?;
        match row {
            None => checks.push(Check::error(
                &format!("extension_{ext}"),
                format!("la extensión {ext} no está disponible en el servidor"),
                "Instala el paquete contrib de PostgreSQL (en Ubuntu: postgresql-contrib o postgresql-<versión>)",
            )),
            Some((default, None)) => checks.push(Check::ok(
                &format!("extension_{ext}"),
                format!("disponible ({default}); se instalará con las migraciones"),
            )),
            Some((default, Some(installed))) if installed != default => checks.push(Check::warn(
                &format!("extension_{ext}"),
                format!("instalada {installed}, disponible {default}"),
                "Se actualizará a la versión más reciente al aplicar migraciones",
            )),
            Some((default, Some(_))) => checks.push(Check::ok(&format!("extension_{ext}"), format!("instalada ({default})"))),
        }
    }

    Ok(Preflight { checks })
}

/// Aplica migraciones pendientes y deja las extensiones en su versión más reciente.
pub async fn migrate(pool: &PgPool) -> Result<(), sqlx::migrate::MigrateError> {
    MIGRATOR.run(pool).await?;
    for ext in REQUIRED_EXTENSIONS {
        // ext viene de una constante: no hay riesgo de inyección
        let sql = format!("ALTER EXTENSION {ext} UPDATE");
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(pool)
            .await
            .map_err(sqlx::migrate::MigrateError::Execute)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize)]
pub struct MigrationStatus {
    pub version: i64,
    pub description: String,
    pub applied: bool,
}

/// Estado de cada migración embebida.
pub async fn migration_status(pool: &PgPool) -> Result<Vec<MigrationStatus>, sqlx::Error> {
    let exists: bool =
        sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
            .fetch_one(pool)
            .await?;
    let applied: Vec<i64> = if exists {
        sqlx::query_scalar("SELECT version FROM _sqlx_migrations WHERE success")
            .fetch_all(pool)
            .await?
    } else {
        Vec::new()
    };
    Ok(MIGRATOR
        .iter()
        .filter(|m| !m.migration_type.is_down_migration())
        .map(|m| MigrationStatus {
            version: m.version,
            description: m.description.to_string(),
            applied: applied.contains(&m.version),
        })
        .collect())
}

pub async fn pending_migrations(pool: &PgPool) -> Result<usize, sqlx::Error> {
    Ok(migration_status(pool)
        .await?
        .iter()
        .filter(|m| !m.applied)
        .count())
}
