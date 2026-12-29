//! `kimeku db`: crear, validar, migrar, estado, respaldo y restauración.

use std::io::IsTerminal;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::Command as Proc;

use anyhow::{Context, bail};
use kimeku_core::Config;
use sqlx::PgPool;

use super::{Ctx, pg, ui};
use crate::cli::DbCommand;

pub async fn run(ctx: &Ctx, cmd: DbCommand) -> anyhow::Result<()> {
    match cmd {
        DbCommand::Create {
            admin_url,
            reset_password,
        } => create(ctx, admin_url, reset_password).await,
        DbCommand::Check => check(ctx).await,
        DbCommand::Migrate => migrate(ctx).await,
        DbCommand::Status => status(ctx).await,
        DbCommand::Backup { output } => backup(ctx, output).await,
        DbCommand::Restore { file, yes } => restore(ctx, &file, yes).await,
    }
}

async fn create(ctx: &Ctx, admin_url: Option<String>, reset: bool) -> anyhow::Result<()> {
    let admin_url = match admin_url {
        Some(u) => u,
        None if std::io::stdin().is_terminal() => dialoguer::Password::new()
            .with_prompt("URL del superusuario de PostgreSQL (no se guarda)")
            .interact()?,
        None => bail!("falta --admin-url (o KIMEKU_SETUP_ADMIN_URL)"),
    };
    let cfg = ctx.load_config()?;
    let admin = pg::admin_connect(&admin_url).await?;
    let res = pg::provision(&admin, &cfg, &ctx.secrets_path(), reset).await;
    admin.close().await;
    res?;
    // Verificar que las credenciales guardadas funcionan
    let cfg = ctx.load_config()?;
    let pool = ctx.connect(&cfg).await?;
    ui::ok(format!("conexión como {}", super::pg::db_display(&cfg)));
    pool.close().await;
    ui::info("Siguiente paso: kimeku db check && kimeku db migrate (o kimeku setup)");
    Ok(())
}

/// Ejecuta el preflight e imprime el resultado. Devuelve error si hay fallos.
async fn preflight_or_fail(ctx: &Ctx, pool: &PgPool) -> anyhow::Result<()> {
    let pf = kimeku_core::db::preflight(pool).await?;
    if ctx.json {
        ui::print_json(&pf)?;
    } else {
        for c in &pf.checks {
            ui::check(c);
        }
    }
    if pf.has_errors() {
        bail!("PostgreSQL no cumple los requisitos");
    }
    Ok(())
}

async fn check(ctx: &Ctx) -> anyhow::Result<()> {
    let (cfg, pool) = ctx.config_and_pool().await?;
    if !ctx.json {
        ui::title(&format!("PostgreSQL: {}", super::pg::db_display(&cfg)));
    }
    let r = preflight_or_fail(ctx, &pool).await;
    pool.close().await;
    r
}

async fn migrate(ctx: &Ctx) -> anyhow::Result<()> {
    let (_cfg, pool) = ctx.config_and_pool().await?;
    preflight_or_fail(ctx, &pool).await?;
    let pending = kimeku_core::db::pending_migrations(&pool).await?;
    let sp = ui::spinner("aplicando migraciones…");
    let res = kimeku_core::db::migrate(&pool).await;
    sp.finish_and_clear();
    res?;
    if pending == 0 {
        ui::ok("esquema al día (extensiones actualizadas a su versión más reciente)");
    } else {
        ui::ok(format!("{pending} migración(es) aplicada(s)"));
    }
    pool.close().await;
    Ok(())
}

async fn status(ctx: &Ctx) -> anyhow::Result<()> {
    let (_cfg, pool) = ctx.config_and_pool().await?;
    let st = kimeku_core::db::migration_status(&pool).await?;
    pool.close().await;
    if ctx.json {
        return ui::print_json(&st);
    }
    for m in &st {
        let line = format!("{} {}", m.version, m.description);
        if m.applied {
            ui::ok(line);
        } else {
            ui::warn(format!("{line} (pendiente)"));
        }
    }
    let pending = st.iter().filter(|m| !m.applied).count();
    if pending > 0 {
        ui::hint("kimeku db backup && kimeku db migrate");
    }
    Ok(())
}

/// Busca un ejecutable en el PATH.
pub fn find_in_path(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|d| d.join(name))
        .find(|p| p.is_file())
}

/// `pg_dump (PostgreSQL) 18.7` → 18
pub fn parse_tool_major(version_output: &str) -> Option<u32> {
    version_output
        .split_whitespace()
        .find(|w| w.starts_with(|c: char| c.is_ascii_digit()))?
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// Localiza `tool` y comprueba que su versión mayor sea >= la del servidor.
fn pg_tool(tool: &str, server_major: u32) -> anyhow::Result<PathBuf> {
    let Some(bin) = find_in_path(tool) else {
        bail!(
            "no se encontró {tool} en el PATH. En Ubuntu: sudo apt install postgresql-client-{server_major}"
        );
    };
    let out = Proc::new(&bin)
        .arg("--version")
        .output()
        .with_context(|| format!("no se pudo ejecutar {}", bin.display()))?;
    let text = String::from_utf8_lossy(&out.stdout);
    let major = parse_tool_major(&text)
        .with_context(|| format!("versión de {tool} no reconocida: {}", text.trim()))?;
    if major < server_major {
        bail!(
            "{} es versión {major} pero el servidor es {server_major}: instala postgresql-client-{server_major} \
             o pon su carpeta bin primero en el PATH",
            bin.display()
        );
    }
    Ok(bin)
}

/// URL de conexión sin contraseña + contraseña aparte (para PGPASSWORD).
fn split_password(cfg: &Config) -> anyhow::Result<(String, Option<String>)> {
    let mut u = url::Url::parse(&cfg.database_url()).context("URL de base de datos inválida")?;
    let pw = u.password().map(percent_decode);
    let _ = u.set_password(None);
    Ok((u.to_string(), pw))
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let Ok(b) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

async fn server_major(pool: &PgPool) -> anyhow::Result<u32> {
    let num: i32 = sqlx::query_scalar("SELECT current_setting('server_version_num')::int")
        .fetch_one(pool)
        .await?;
    Ok(pg::major_of(num))
}

async fn backup(ctx: &Ctx, output: Option<PathBuf>) -> anyhow::Result<()> {
    let (cfg, pool) = ctx.config_and_pool().await?;
    let major = server_major(&pool).await?;
    pool.close().await;
    let bin = pg_tool("pg_dump", major)?;
    let out = output.unwrap_or_else(|| {
        PathBuf::from(format!(
            "kimeku-{}.dump",
            jiff::Timestamp::now().strftime("%Y%m%d-%H%M%S")
        ))
    });
    // Crear el archivo con 0600 (un respaldo contiene datos sensibles).
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&out)
        .with_context(|| format!("no se pudo crear {} (¿ya existe?)", out.display()))?;
    let (url, pw) = split_password(&cfg)?;
    let mut cmd = Proc::new(&bin);
    cmd.args(["--format=custom", "--no-password", "--file"])
        .arg(&out)
        .arg("--dbname")
        .arg(&url);
    if let Some(pw) = &pw {
        cmd.env("PGPASSWORD", pw);
    }
    let status = cmd
        .status()
        .with_context(|| format!("no se pudo ejecutar {}", bin.display()))?;
    if !status.success() {
        let _ = std::fs::remove_file(&out);
        bail!("pg_dump terminó con error ({status})");
    }
    let size = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    if ctx.json {
        ui::print_json(&serde_json::json!({ "file": out, "bytes": size }))?;
    } else {
        ui::ok(format!(
            "respaldo creado: {} ({} KB, permisos 0600)",
            out.display(),
            size / 1024
        ));
    }
    Ok(())
}

async fn restore(ctx: &Ctx, file: &Path, yes: bool) -> anyhow::Result<()> {
    if !file.is_file() {
        bail!("no existe el archivo {}", file.display());
    }
    let (cfg, pool) = ctx.config_and_pool().await?;
    let major = server_major(&pool).await?;
    pool.close().await;
    let bin = pg_tool("pg_restore", major)?;

    // Validar que sea un respaldo en formato custom antes de pedir confirmación.
    let list = Proc::new(&bin)
        .arg("--list")
        .arg(file)
        .output()
        .with_context(|| format!("no se pudo ejecutar {}", bin.display()))?;
    if !list.status.success() {
        bail!(
            "{} no es un respaldo válido de pg_dump (formato custom)",
            file.display()
        );
    }

    if !yes {
        if !std::io::stdin().is_terminal() {
            bail!("la restauración reemplaza los datos actuales: confirma con --yes");
        }
        ui::warn(format!(
            "Se REEMPLAZARÁN los datos de {} con {}",
            super::pg::db_display(&cfg),
            file.display()
        ));
        ui::hint(
            "Detén el servidor antes (sudo systemctl stop kimeku) y haz un respaldo actual (kimeku db backup)",
        );
        let ok = dialoguer::Confirm::new()
            .with_prompt("¿Continuar?")
            .default(false)
            .interact()?;
        if !ok {
            bail!("restauración cancelada");
        }
    }
    let (url, pw) = split_password(&cfg)?;
    let mut cmd = Proc::new(&bin);
    cmd.args([
        "--clean",
        "--if-exists",
        "--no-owner",
        "--no-acl",
        "--single-transaction",
        "--exit-on-error",
        "--no-password",
        "--dbname",
    ])
    .arg(&url)
    .arg(file);
    if let Some(pw) = &pw {
        cmd.env("PGPASSWORD", pw);
    }
    let status = cmd
        .status()
        .with_context(|| format!("no se pudo ejecutar {}", bin.display()))?;
    if !status.success() {
        bail!("pg_restore terminó con error ({status}); la transacción se deshizo");
    }
    ui::ok(format!("respaldo restaurado desde {}", file.display()));
    ui::hint("Verifica con: kimeku db status && kimeku doctor");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_version_parsing() {
        assert_eq!(parse_tool_major("pg_dump (PostgreSQL) 18.7\n"), Some(18));
        assert_eq!(parse_tool_major("pg_restore (PostgreSQL) 19.0"), Some(19));
        assert_eq!(
            parse_tool_major("pg_dump (PostgreSQL) 16.6 (Ubuntu 16.6-0ubuntu0.24.04.1)"),
            Some(16)
        );
        assert_eq!(parse_tool_major("nada"), None);
    }

    #[test]
    fn password_is_split_from_url() {
        let cfg = Config {
            db_password: Some("p@ss:/w%".into()),
            ..Default::default()
        };
        let (url, pw) = split_password(&cfg).unwrap();
        assert!(!url.contains("p%40ss"));
        assert!(url.starts_with("postgresql://kimeku@localhost:5432/kimeku"));
        assert_eq!(pw.as_deref(), Some("p@ss:/w%"));
    }
}
