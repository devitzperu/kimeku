//! Administración de PostgreSQL con un superusuario: versión, rol y base de datos de Kimeku.
//!
//! La URL del superusuario solo se usa durante el comando: nunca se guarda ni se imprime.
//! Las contraseñas se envían como verificador SCRAM-SHA-256 calculado aquí, para que la
//! contraseña en claro no aparezca en los logs del servidor aunque registre las sentencias.

use std::path::Path;

use anyhow::bail;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use kimeku_core::Config;
use kimeku_core::config::{PG_MIN_MAJOR, PG_RECOMMENDED_MAJOR};
use kimeku_core::crypto::{SecretFormat, fill_random, generate_secret};
use kimeku_core::secrets_file::{self, SecretsFile};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use zeroize::Zeroizing;

use super::ui;

/// Veredicto sobre la versión del servidor PostgreSQL.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PgVersionVerdict {
    /// Menor que el mínimo: no se puede continuar.
    TooOld,
    /// Soportada, pero se recomienda actualizar.
    Supported,
    /// Versión recomendada o superior.
    Recommended,
}

/// Decide a partir de `server_version_num` (ej. 180007 → 18.7).
pub fn pg_version_verdict(server_version_num: i32) -> PgVersionVerdict {
    let major = (server_version_num / 10000) as u32;
    if major < PG_MIN_MAJOR {
        PgVersionVerdict::TooOld
    } else if major < PG_RECOMMENDED_MAJOR {
        PgVersionVerdict::Supported
    } else {
        PgVersionVerdict::Recommended
    }
}

pub fn major_of(server_version_num: i32) -> u32 {
    (server_version_num / 10000) as u32
}

/// Nombres de rol/base aceptados: `[a-z_][a-z0-9_]{0,62}`.
pub fn validate_identifier(what: &str, s: &str) -> anyhow::Result<()> {
    let mut chars = s.chars();
    let ok = s.len() <= 63
        && chars
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c == '_')
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if !ok {
        bail!(
            "{what} inválido '{s}': usa solo minúsculas, números y '_' (máximo 63, sin empezar con número)"
        );
    }
    if s.starts_with("pg_") {
        bail!("{what} inválido '{s}': el prefijo pg_ está reservado");
    }
    Ok(())
}

/// Cita un identificador ya validado.
pub fn quote_ident(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

type HmacSha256 = Hmac<Sha256>;

fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
    let mut m = HmacSha256::new_from_slice(key).expect("HMAC acepta cualquier longitud");
    m.update(data);
    m.finalize().into_bytes().into()
}

/// Verificador SCRAM-SHA-256 en el formato que acepta `ALTER ROLE ... PASSWORD`.
pub fn scram_verifier(password: &str, salt: &[u8], iterations: u32) -> String {
    // PBKDF2-HMAC-SHA256 con un solo bloque (dkLen = 32).
    let mut block = salt.to_vec();
    block.extend_from_slice(&1u32.to_be_bytes());
    let mut u = hmac(password.as_bytes(), &block);
    let mut salted = u;
    for _ in 1..iterations {
        u = hmac(password.as_bytes(), &u);
        for (s, x) in salted.iter_mut().zip(u.iter()) {
            *s ^= x;
        }
    }
    let client_key = hmac(&salted, b"Client Key");
    let stored_key: [u8; 32] = Sha256::digest(client_key).into();
    let server_key = hmac(&salted, b"Server Key");
    format!(
        "SCRAM-SHA-256${iterations}:{}${}:{}",
        STANDARD.encode(salt),
        STANDARD.encode(stored_key),
        STANDARD.encode(server_key)
    )
}

/// Literal SQL con el verificador SCRAM de `password` (solo hex, validado).
pub fn password_literal(password: &str) -> anyhow::Result<String> {
    if password.len() < 32 || !password.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("contraseña generada con formato inesperado");
    }
    let mut salt = [0u8; 16];
    fill_random(&mut salt);
    let v = scram_verifier(password, &salt, 4096);
    // El verificador solo contiene base64, '$' y ':'; nunca comillas.
    debug_assert!(!v.contains('\''));
    if v.contains('\'') || v.contains('\\') {
        bail!("verificador SCRAM inesperado");
    }
    Ok(format!("'{v}'"))
}

/// Nueva contraseña de base de datos: 64 caracteres hex (256 bits).
pub fn new_db_password() -> Zeroizing<String> {
    Zeroizing::new(generate_secret(64, SecretFormat::Hex))
}

/// URL sin contraseña, para mostrar.
///
/// Quita la contraseña de la autoridad (`user:pass@`) y los parámetros de consulta que
/// la llevan (`?password=...`, aceptado por libpq/sqlx), conservando los demás.
pub fn redact_url(raw: &str) -> String {
    match url::Url::parse(raw) {
        Ok(mut u) => {
            let _ = u.set_password(None);
            if u.query().is_some() {
                let kept: Vec<(String, String)> = u
                    .query_pairs()
                    .filter(|(k, _)| !k.eq_ignore_ascii_case("password"))
                    .map(|(k, v)| (k.into_owned(), v.into_owned()))
                    .collect();
                if kept.is_empty() {
                    u.set_query(None);
                } else {
                    u.query_pairs_mut().clear().extend_pairs(kept);
                }
            }
            u.to_string()
        }
        Err(_) => "(url inválida)".into(),
    }
}

/// Conexión configurada, sin contraseña.
pub fn db_display(cfg: &Config) -> String {
    redact_url(&cfg.database_url())
}

/// Conecta con la URL de superusuario y valida versión y privilegios. No crea nada.
pub async fn admin_connect(admin_url: &str) -> anyhow::Result<PgPool> {
    let pool = match kimeku_core::db::connect_small(admin_url).await {
        Ok(p) => p,
        Err(e) => {
            let msg = format!(
                "no se pudo conectar con la URL de administrador ({}): {e}",
                redact_url(admin_url)
            );
            ui::fail(&msg);
            ui::hint(
                "Comprueba que PostgreSQL esté en marcha y la URL (usuario, contraseña, puerto)",
            );
            bail!(msg);
        }
    };
    let (num, full): (i32, String) =
        sqlx::query_as("SELECT current_setting('server_version_num')::int, version()")
            .fetch_one(&pool)
            .await?;
    let short = full
        .split_whitespace()
        .take(2)
        .collect::<Vec<_>>()
        .join(" ");
    match pg_version_verdict(num) {
        PgVersionVerdict::TooOld => {
            ui::fail(format!(
                "{short}: Kimeku requiere PostgreSQL {PG_MIN_MAJOR} o superior; no se creó nada"
            ));
            ui::hint(format!(
                "Instala PostgreSQL {PG_RECOMMENDED_MAJOR} (recomendado) o {PG_MIN_MAJOR}: \
                 https://www.postgresql.org/download/linux/ubuntu/"
            ));
            bail!("versión de PostgreSQL no soportada; no se creó nada");
        }
        PgVersionVerdict::Supported => {
            ui::warn(format!(
                "{short}: soportado (se recomienda PostgreSQL {PG_RECOMMENDED_MAJOR})"
            ));
        }
        PgVersionVerdict::Recommended => ui::ok(short),
    }
    let (sup, createrole, createdb): (bool, bool, bool) = sqlx::query_as(
        "SELECT rolsuper, rolcreaterole, rolcreatedb FROM pg_roles WHERE rolname = current_user",
    )
    .fetch_one(&pool)
    .await?;
    if !(sup || (createrole && createdb)) {
        ui::fail("el usuario de --admin-url no puede crear roles ni bases de datos");
        ui::hint(
            "Usa un superusuario, p. ej.: sudo -u postgres psql (o un rol con CREATEROLE y CREATEDB)",
        );
        bail!("privilegios insuficientes en --admin-url; no se creó nada");
    }
    ui::ok("conexión de administrador (privilegios suficientes)");
    Ok(pool)
}

/// Qué se hizo al preparar rol y base.
#[derive(Debug, Default)]
pub struct ProvisionOutcome {
    pub role_created: bool,
    pub password_reset: bool,
    pub db_created: bool,
}

/// Crea (si falta) el rol y la base de datos de Kimeku y guarda la contraseña en secrets.env.
/// `cfg` debe venir de `Ctx::load_config` (usa db_user/db_name; no admite `database_url`).
pub async fn provision(
    admin: &PgPool,
    cfg: &Config,
    secrets_path: &Path,
    reset_password: bool,
) -> anyhow::Result<ProvisionOutcome> {
    if cfg
        .database_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty())
    {
        bail!(
            "KIMEKU_DATABASE_URL está definida: con --admin-url usa db_host/db_port/db_user/db_name \
             (en kimeku.toml) en lugar de una URL completa"
        );
    }
    let role = cfg.db_user.as_str();
    let db = cfg.db_name.as_str();
    validate_identifier("db_user", role)?;
    validate_identifier("db_name", db)?;
    if super::env_set("KIMEKU_DB_PASSWORD") {
        bail!(
            "KIMEKU_DB_PASSWORD está definida en el entorno: quítala para que kimeku gestione la contraseña en secrets.env"
        );
    }

    let mut out = ProvisionOutcome::default();
    let mut secrets = SecretsFile::load(secrets_path)?;
    let have_password = secrets.contains("KIMEKU_DB_PASSWORD");

    let existing: Option<(bool, bool, bool, bool)> = sqlx::query_as(
        "SELECT rolsuper, rolcreaterole, rolcreatedb, rolcanlogin FROM pg_roles WHERE rolname = $1",
    )
    .bind(role)
    .fetch_optional(admin)
    .await?;

    match existing {
        None => {
            let pw = new_db_password();
            let sql = format!(
                "CREATE ROLE {} WITH LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOREPLICATION NOBYPASSRLS PASSWORD {}",
                quote_ident(role),
                password_literal(&pw)?
            );
            sqlx::query(sqlx::AssertSqlSafe(sql)).execute(admin).await?;
            // Guardar la contraseña; si falla, deshacer el rol para no dejarlo huérfano.
            if let Err(e) = save_password(&mut secrets, secrets_path, &pw) {
                let _ = sqlx::query(sqlx::AssertSqlSafe(format!(
                    "DROP ROLE {}",
                    quote_ident(role)
                )))
                .execute(admin)
                .await;
                return Err(e.context("no se pudo guardar la contraseña; se eliminó el rol creado"));
            }
            out.role_created = true;
            ui::ok(format!(
                "rol {role} creado (LOGIN, sin superusuario) con contraseña aleatoria de 64 caracteres guardada en secrets.env"
            ));
        }
        Some((sup, createrole, _createdb, canlogin)) => {
            if sup || createrole {
                ui::warn(format!(
                    "el rol {role} ya existe y tiene privilegios elevados (superusuario o CREATEROLE)"
                ));
                ui::hint(format!(
                    "Recomendado: ALTER ROLE {role} NOSUPERUSER NOCREATEROLE;"
                ));
            }
            if !canlogin {
                ui::fail(format!("el rol {role} ya existe pero no tiene LOGIN"));
                ui::hint(format!("ALTER ROLE {role} LOGIN;"));
                bail!("rol sin LOGIN");
            }
            if have_password && !reset_password {
                ui::ok(format!(
                    "rol {role} ya existe (se usa la contraseña de secrets.env)"
                ));
            } else if reset_password {
                let pw = new_db_password();
                let previous = secrets.clone();
                if let Some(b) = secrets_file::backup(secrets_path)? {
                    ui::info(format!("copia de seguridad: {}", b.display()));
                }
                let sql = format!(
                    "ALTER ROLE {} WITH PASSWORD {}",
                    quote_ident(role),
                    password_literal(&pw)?
                );
                // Primero se guarda la contraseña nueva; si ALTER ROLE falla, se restaura el archivo.
                save_password(&mut secrets, secrets_path, &pw)?;
                if let Err(e) = sqlx::query(sqlx::AssertSqlSafe(sql)).execute(admin).await {
                    previous.write_atomic(secrets_path)?;
                    return Err(
                        anyhow::Error::from(e).context("ALTER ROLE falló; secrets.env sin cambios")
                    );
                }
                out.password_reset = true;
                ui::ok(format!(
                    "rol {role} ya existía: contraseña nueva asignada y guardada en secrets.env"
                ));
            } else {
                ui::fail(format!(
                    "el rol {role} ya existe pero secrets.env no tiene KIMEKU_DB_PASSWORD"
                ));
                ui::hint(
                    "Si el rol es de Kimeku, vuelve a ejecutar con --reset-db-password (setup) o --reset-password (db create).\n\
                     Si pertenece a otra aplicación, elige otro nombre con --db-user (o db_user en kimeku.toml).",
                );
                bail!("falta la contraseña del rol {role}");
            }
        }
    }

    // Base de datos
    let db_row: Option<(String, String)> = sqlx::query_as(
        "SELECT pg_get_userbyid(datdba)::text, pg_encoding_to_char(encoding) FROM pg_database WHERE datname = $1",
    )
    .bind(db)
    .fetch_optional(admin)
    .await?;
    match db_row {
        None => {
            let sql = format!(
                "CREATE DATABASE {} WITH OWNER {} ENCODING 'UTF8' TEMPLATE template0",
                quote_ident(db),
                quote_ident(role)
            );
            if let Err(e) = sqlx::query(sqlx::AssertSqlSafe(sql)).execute(admin).await {
                ui::fail(format!("no se pudo crear la base de datos {db}: {e}"));
                ui::hint(
                    "Si el error menciona la configuración regional (locale), inicializa el clúster con una \
                     configuración UTF-8 (p. ej. C.UTF-8 o es_PE.UTF-8)",
                );
                bail!("no se pudo crear la base de datos");
            }
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "REVOKE ALL ON DATABASE {} FROM PUBLIC",
                quote_ident(db)
            )))
            .execute(admin)
            .await?;
            out.db_created = true;
            ui::ok(format!("base de datos {db} creada (UTF8, dueño {role})"));
        }
        Some((owner, encoding)) => {
            if owner != role {
                ui::fail(format!(
                    "la base de datos {db} ya existe y su dueño es {owner}, no {role}"
                ));
                ui::hint(format!(
                    "Si es de Kimeku: ALTER DATABASE {db} OWNER TO {role};  Si no, elige otro nombre con --db-name."
                ));
                bail!("la base de datos {db} pertenece a otro rol");
            }
            if encoding != "UTF8" {
                ui::fail(format!("la base de datos {db} usa {encoding}, no UTF8"));
                bail!("codificación no soportada");
            }
            ui::ok(format!("base de datos {db} ya existe (UTF8, dueño {role})"));
        }
    }
    Ok(out)
}

fn save_password(secrets: &mut SecretsFile, path: &Path, pw: &str) -> anyhow::Result<()> {
    secrets.set("KIMEKU_DB_PASSWORD", pw)?;
    secrets.write_atomic(path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_decision() {
        assert_eq!(pg_version_verdict(160004), PgVersionVerdict::TooOld);
        assert_eq!(pg_version_verdict(170009), PgVersionVerdict::TooOld);
        assert_eq!(pg_version_verdict(180000), PgVersionVerdict::Supported);
        assert_eq!(pg_version_verdict(180007), PgVersionVerdict::Supported);
        assert_eq!(pg_version_verdict(190000), PgVersionVerdict::Recommended);
        assert_eq!(pg_version_verdict(200001), PgVersionVerdict::Recommended);
        assert_eq!(major_of(180007), 18);
    }

    #[test]
    fn redact_url_strips_password_everywhere() {
        let r = redact_url("postgresql://u:secreta@h:5432/db?sslmode=require&password=otra");
        assert!(!r.contains("secreta") && !r.contains("otra"), "{r}");
        assert!(r.contains("sslmode=require"), "{r}");
        let r = redact_url("postgresql://u@h/db?PASSWORD=x");
        assert_eq!(r, "postgresql://u@h/db");
    }

    #[test]
    fn identifiers() {
        assert!(validate_identifier("db_user", "kimeku").is_ok());
        assert!(validate_identifier("db_user", "kimeku_test_1").is_ok());
        for bad in [
            "",
            "1abc",
            "Kimeku",
            "a-b",
            "a\"b",
            "pg_x",
            "a b",
            &"a".repeat(64),
        ] {
            assert!(validate_identifier("db_user", bad).is_err(), "{bad}");
        }
        assert_eq!(quote_ident("ab"), "\"ab\"");
    }

    #[test]
    fn scram_matches_rfc7677_vector() {
        // RFC 7677: user / pencil, salt W22ZaJ0SNY7soEsUEjb6gQ==, 4096 iteraciones.
        let salt = STANDARD.decode("W22ZaJ0SNY7soEsUEjb6gQ==").unwrap();
        let v = scram_verifier("pencil", &salt, 4096);
        // ServerKey/StoredKey derivados del vector (ServerSignature verificada en el RFC).
        assert!(v.starts_with("SCRAM-SHA-256$4096:W22ZaJ0SNY7soEsUEjb6gQ==$"));
        let (_, keys) = v.rsplit_once('$').unwrap();
        let (stored, server) = keys.split_once(':').unwrap();
        assert_eq!(STANDARD.decode(stored).unwrap().len(), 32);
        assert_eq!(STANDARD.decode(server).unwrap().len(), 32);
        assert_eq!(
            v,
            "SCRAM-SHA-256$4096:W22ZaJ0SNY7soEsUEjb6gQ==$WG5d8oPm3OtcPnkdi4Uo7BkeZkBFzpcXkuLmtbsT4qY=:wfPLwcE6nTWhTAmQ7tl2KeoiWGPlZqQxSrmfPwDl2dU="
        );
    }

    #[test]
    fn password_literal_only_accepts_hex() {
        assert!(password_literal("abc").is_err());
        assert!(password_literal(&"z".repeat(64)).is_err());
        let lit = password_literal(&new_db_password()).unwrap();
        assert!(lit.starts_with("'SCRAM-SHA-256$4096:") && lit.ends_with('\''));
    }
}
