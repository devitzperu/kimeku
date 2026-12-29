//! `kimeku setup`: asistente de instalación.
//!
//! Valida cada requisito y se detiene en el primer fallo bloqueante. Se puede volver a
//! ejecutar: en una instalación ya configurada valida y reporta sin romper nada.

use std::io::IsTerminal;

use anyhow::bail;
use kimeku_core::Config;
use kimeku_core::crypto::{SecretFormat, generate_secret};
use kimeku_core::secrets_file::{self, SecretsFile};
use sqlx::PgPool;
use zeroize::Zeroizing;

use super::init::{
    apply_overrides, new_encryption_keyring, new_session_keyring, override_conflicts,
    secrets_header, write_toml,
};
use super::system::{self, PortStatus};
use super::{Ctx, pg, ui, validate_email};
use crate::cli::SetupArgs;

const STEPS: usize = 8;

fn step(n: usize, title: &str) {
    ui::section(&format!("[{n}/{STEPS}] {title}"));
}

/// Detiene la instalación sin volver a imprimir (el paso ya mostró su ✖).
fn stop(e: anyhow::Error) -> anyhow::Error {
    anyhow::anyhow!("instalación detenida: {e:#}")
}

/// Falla mostrando ✖ y una pista.
fn abort(msg: &str, hint: Option<&str>) -> anyhow::Error {
    ui::fail(msg);
    if let Some(h) = hint {
        ui::hint(h);
    }
    anyhow::anyhow!("instalación detenida: {msg}")
}

pub async fn run(ctx: &Ctx, mut args: SetupArgs) -> anyhow::Result<()> {
    let interactive = !args.yes;
    if interactive && !std::io::stdin().is_terminal() {
        bail!(
            "no hay terminal interactiva: usa `kimeku setup --yes` con opciones o variables de entorno"
        );
    }
    ui::title(&format!("Kimeku {} · instalación", kimeku_core::VERSION));
    ui::info(format!("directorio: {}", ctx.dir.display()));

    // ───────────── 1. Sistema ─────────────
    step(1, "Sistema");
    if !system::is_linux() {
        return Err(abort(
            &format!(
                "sistema operativo no soportado: {} (solo Linux por ahora)",
                std::env::consts::OS
            ),
            Some("Instala Kimeku en Linux (Ubuntu es la plataforma principal)"),
        ));
    }
    ui::ok("Linux");
    match system::ensure_dir(&ctx.dir) {
        Ok(true) => ui::ok(format!("directorio {} creado", ctx.dir.display())),
        Ok(false) => {}
        Err(e) => {
            return Err(abort(
                &format!("no se pudo crear {}: {e}", ctx.dir.display()),
                None,
            ));
        }
    }
    if let Err(e) = system::check_writable(&ctx.dir) {
        return Err(abort(
            &e,
            Some("Ejecuta setup con un usuario que pueda escribir en el directorio, o usa --dir"),
        ));
    }
    ui::ok("directorio de instalación con permisos de escritura");
    if !system::has_tzdata() {
        return Err(abort(
            "no se encontró la base de zonas horarias IANA del sistema",
            Some(
                "Instala el paquete tzdata (Ubuntu: sudo apt install tzdata) y vuelve a ejecutar setup",
            ),
        ));
    }
    ui::ok("zonas horarias del sistema (tzdata)");

    // ───────────── 2. Configuración ─────────────
    step(2, "Configuración");
    let toml_path = ctx.config_path();
    let secrets_path = ctx.secrets_path();

    // secrets.env: permisos seguros (antes de leer nada)
    if let Err(e) = secrets_file::check_permissions(&secrets_path) {
        return Err(abort(&e.to_string(), None));
    }

    if toml_path.exists() {
        let cfg = ctx
            .load_config()
            .map_err(|e| abort(&format!("{e:#}"), None))?;
        let conflicts = override_conflicts(&cfg, &args.cfg);
        if !conflicts.is_empty() {
            for c in &conflicts {
                ui::fail(c);
            }
            return Err(abort(
                "las opciones no coinciden con kimeku.toml existente",
                Some("Edita kimeku.toml, quita esas opciones, o regenera con: kimeku init --force"),
            ));
        }
        ui::ok(format!("{} ya existe (se conserva)", toml_path.display()));
    } else {
        let mut cfg = Config::default();
        // Por defecto, la base de Kimeku vive en el mismo servidor que --admin-url.
        if let Some(admin) = args.admin_url.as_deref()
            && let Ok(u) = url::Url::parse(admin)
        {
            if args.cfg.db_host.is_none()
                && let Some(h) = u.host_str()
            {
                cfg.db_host = h.trim_start_matches('[').trim_end_matches(']').to_string();
            }
            if args.cfg.db_port.is_none()
                && let Some(p) = u.port()
            {
                cfg.db_port = p;
            }
        }
        apply_overrides(&mut cfg, &args.cfg);
        if args.cfg.public_url.is_none() {
            cfg.public_url = format!("http://localhost:{}", cfg.port);
        }
        if interactive {
            prompt_config(&mut cfg, &args)?;
        }
        if let Err(e) = cfg.validate() {
            return Err(abort(&e.to_string(), None));
        }
        write_toml(&toml_path, &cfg).map_err(|e| abort(&format!("{e:#}"), None))?;
        ui::ok(format!("{} creado", toml_path.display()));
    }

    if !secrets_path.exists() {
        secrets_header()
            .write_atomic(&secrets_path)
            .map_err(|e| abort(&e.to_string(), None))?;
        ui::ok(format!("{} creado (0600)", secrets_path.display()));
    } else {
        ui::ok(format!("{} con permisos seguros", secrets_path.display()));
    }

    let mut cfg = ctx
        .load_config()
        .map_err(|e| abort(&format!("{e:#}"), None))?;
    ui::ok(format!("URL pública: {}", cfg.public_url));
    if !cfg.is_https() && !is_local_url(&cfg.public_url) {
        ui::warn("la URL pública no usa https: las cookies no serán Secure");
        ui::hint(
            "En producción, pon Kimeku detrás de un proxy con TLS (nginx, Caddy) y usa https://",
        );
    }

    let data_dir = ctx.data_dir(&cfg);
    match system::ensure_dir(&data_dir) {
        Ok(created) => {
            if let Err(e) = system::check_writable(&data_dir) {
                return Err(abort(&e, None));
            }
            ui::ok(format!(
                "directorio de datos {}{}",
                data_dir.display(),
                if created { " (creado)" } else { "" }
            ));
        }
        Err(e) => {
            return Err(abort(
                &format!(
                    "no se pudo crear el directorio de datos {}: {e}",
                    data_dir.display()
                ),
                None,
            ));
        }
    }

    match system::port_status(&cfg.host, cfg.port).await {
        PortStatus::Free => ui::ok(format!("puerto {}:{} libre", cfg.host, cfg.port)),
        PortStatus::Kimeku(v) => ui::warn(format!(
            "Kimeku {v} ya está corriendo en {}:{} (se continúa: instalación existente)",
            cfg.host, cfg.port
        )),
        PortStatus::Busy => {
            return Err(abort(
                &format!(
                    "el puerto {}:{} está ocupado por otro programa",
                    cfg.host, cfg.port
                ),
                Some("Cambia `port` en kimeku.toml (o --port) o libera el puerto (ss -ltnp)"),
            ));
        }
        PortStatus::Error(e) => {
            return Err(abort(
                &format!("no se puede escuchar en {}:{}: {e}", cfg.host, cfg.port),
                Some("Revisa `host` en kimeku.toml"),
            ));
        }
    }

    // ───────────── 3. PostgreSQL ─────────────
    step(3, "PostgreSQL");
    let has_credentials = cfg
        .database_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty())
        || cfg.db_password.as_deref().is_some_and(|p| !p.is_empty());

    if args.admin_url.is_none() && !has_credentials && interactive {
        args.admin_url = prompt_admin_url()?;
    }

    if let Some(admin_url) = args.admin_url.as_deref() {
        let admin = pg::admin_connect(admin_url).await.map_err(stop)?;
        let res = pg::provision(&admin, &cfg, &secrets_path, args.reset_db_password).await;
        admin.close().await;
        res.map_err(stop)?;
        cfg = ctx
            .load_config()
            .map_err(|e| abort(&format!("{e:#}"), None))?;
    } else if !has_credentials {
        return Err(abort(
            "no hay credenciales de PostgreSQL",
            Some(
                "Opción 1: kimeku setup --admin-url postgresql://postgres@localhost/postgres (crea rol y base)\n\
                 Opción 2: crea el rol y la base a mano y pon KIMEKU_DB_PASSWORD en secrets.env",
            ),
        ));
    }

    let pool = match kimeku_core::db::connect_small(&cfg.database_url()).await {
        Ok(p) => p,
        Err(e) => {
            return Err(abort(
                &format!(
                    "no se pudo conectar como {} ({}): {e}",
                    cfg.db_user,
                    super::pg::db_display(&cfg)
                ),
                Some(
                    "Comprueba que PostgreSQL esté en marcha, la contraseña en secrets.env y pg_hba.conf \
                     (scram-sha-256 para el usuario de Kimeku)",
                ),
            ));
        }
    };
    ui::ok(format!("conexión como {}", super::pg::db_display(&cfg)));

    // ───────────── 4. Requisitos de PostgreSQL ─────────────
    step(4, "Requisitos de PostgreSQL");
    let pf = kimeku_core::db::preflight(&pool)
        .await
        .map_err(|e| abort(&format!("no se pudo validar el servidor: {e}"), None))?;
    for c in &pf.checks {
        ui::check(c);
    }
    if pf.has_errors() {
        return Err(abort(
            "PostgreSQL no cumple los requisitos (ver arriba)",
            Some("Corrige los puntos marcados con ✖ y vuelve a ejecutar kimeku setup"),
        ));
    }

    // ───────────── 5. Secretos ─────────────
    step(5, "Secretos");
    ensure_secrets(ctx, &cfg).map_err(|e| abort(&format!("{e:#}"), None))?;
    cfg = ctx
        .load_config()
        .map_err(|e| abort(&format!("{e:#}"), None))?;
    match cfg.session_keyring() {
        Ok(r) => ui::ok(format!(
            "llavero de sesiones ({} clave(s), activa {})",
            r.len(),
            r[0].0
        )),
        Err(e) => {
            return Err(abort(
                &e.to_string(),
                Some("kimeku secrets rotate session --force"),
            ));
        }
    }
    match cfg.keyring() {
        Ok(k) => ui::ok(format!(
            "llavero de cifrado (activa {})",
            k.active_kid().unwrap_or("?")
        )),
        Err(e) => return Err(abort(&e.to_string(), None)),
    }

    // ───────────── 6. Migraciones ─────────────
    step(6, "Migraciones");
    let pending = kimeku_core::db::pending_migrations(&pool)
        .await
        .map_err(|e| abort(&format!("{e}"), None))?;
    // Aunque no haya pendientes, se actualizan las extensiones a su versión más reciente.
    let sp = ui::spinner("aplicando migraciones…");
    let res = kimeku_core::db::migrate(&pool).await;
    sp.finish_and_clear();
    res.map_err(|e| abort(&format!("error al aplicar migraciones: {e}"), None))?;
    if pending == 0 {
        ui::ok("esquema al día; extensiones en su versión más reciente");
    } else {
        ui::ok(format!(
            "{pending} migración(es) aplicada(s); extensiones en su versión más reciente"
        ));
    }

    // ───────────── 7. Organización y administrador ─────────────
    step(7, "Organización y primer administrador");
    let org_id = ensure_org(&pool, &args, interactive)
        .await
        .map_err(|e| abort(&format!("{e:#}"), None))?;
    let admin_summary = ensure_admin(&pool, &org_id, &args, interactive)
        .await
        .map_err(|e| abort(&format!("{e:#}"), None))?;

    // ───────────── 8. Resumen ─────────────
    step(8, "Listo");
    ui::ok(format!("Kimeku configurado en {}", ctx.dir.display()));
    if let Some(s) = admin_summary {
        println!("{s}");
    }
    println!();
    println!("Siguientes pasos:");
    let dir_flag = if ctx.dir == std::path::Path::new(".") {
        String::new()
    } else {
        format!(" --dir {}", ctx.dir.display())
    };
    println!("  kimeku{dir_flag} doctor            # diagnóstico completo");
    println!(
        "  kimeku{dir_flag} start             # arranca el servidor en {}",
        cfg.public_url
    );
    println!("  sudo kimeku{dir_flag} service install --user <usuario>   # como servicio systemd");
    println!("  kimeku{dir_flag} vapid generate    # (opcional) notificaciones push");
    pool.close().await;
    Ok(())
}

fn is_local_url(u: &str) -> bool {
    url::Url::parse(u)
        .ok()
        .and_then(|u| u.host_str().map(str::to_string))
        .is_some_and(|h| h == "localhost" || h == "127.0.0.1" || h == "[::1]")
}

fn prompt_config(cfg: &mut Config, args: &SetupArgs) -> anyhow::Result<()> {
    use dialoguer::Input;
    if args.cfg.public_url.is_none() {
        cfg.public_url = Input::<String>::new()
            .with_prompt("URL pública de Kimeku")
            .default(cfg.public_url.clone())
            .validate_with(|s: &String| -> Result<(), String> {
                match url::Url::parse(s) {
                    Ok(u) if u.scheme() == "http" || u.scheme() == "https" => Ok(()),
                    _ => Err("debe ser una URL http(s)".into()),
                }
            })
            .interact_text()?
            .trim_end_matches('/')
            .to_string();
    }
    if args.cfg.port.is_none() {
        cfg.port = Input::new()
            .with_prompt("Puerto del servidor")
            .default(cfg.port)
            .interact_text()?;
    }
    if args.cfg.db_host.is_none() {
        cfg.db_host = Input::new()
            .with_prompt("Servidor de PostgreSQL")
            .default(cfg.db_host.clone())
            .interact_text()?;
    }
    if args.cfg.db_port.is_none() {
        cfg.db_port = Input::new()
            .with_prompt("Puerto de PostgreSQL")
            .default(cfg.db_port)
            .interact_text()?;
    }
    if args.cfg.db_user.is_none() {
        cfg.db_user = Input::new()
            .with_prompt("Usuario (rol) de PostgreSQL para Kimeku")
            .default(cfg.db_user.clone())
            .interact_text()?;
    }
    if args.cfg.db_name.is_none() {
        cfg.db_name = Input::new()
            .with_prompt("Base de datos")
            .default(cfg.db_name.clone())
            .interact_text()?;
    }
    Ok(())
}

fn prompt_admin_url() -> anyhow::Result<Option<String>> {
    let choice = dialoguer::Select::new()
        .with_prompt("¿Cómo preparo la base de datos?")
        .items([
            "Crear rol y base con un superusuario de PostgreSQL (recomendado)",
            "Ya tengo rol y base: pondré KIMEKU_DB_PASSWORD en secrets.env",
        ])
        .default(0)
        .interact()?;
    if choice == 1 {
        return Ok(None);
    }
    let url: String = dialoguer::Password::new()
        .with_prompt("URL del superusuario (ej. postgresql://postgres:clave@localhost/postgres; no se guarda)")
        .interact()?;
    Ok(Some(url))
}

/// Genera los llaveros que falten en secrets.env (no toca los definidos por entorno).
pub fn ensure_secrets(ctx: &Ctx, cfg: &Config) -> anyhow::Result<()> {
    let path = ctx.secrets_path();
    let mut secrets = SecretsFile::load(&path)?;
    let mut changed = false;
    if cfg
        .session_keys
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
    {
        secrets.set("KIMEKU_SESSION_KEYS", &new_session_keyring())?;
        ui::ok("llavero de sesiones generado (s1: 128 caracteres hex = 512 bits)");
        changed = true;
    }
    if cfg
        .encryption_keys
        .as_deref()
        .is_none_or(|s| s.trim().is_empty())
    {
        secrets.set("KIMEKU_ENCRYPTION_KEYS", &new_encryption_keyring())?;
        ui::ok("llavero de cifrado generado (e1: AES-256)");
        changed = true;
    }
    if changed {
        if SecretsFile::load(&path)?.has_entries()
            && let Some(b) = secrets_file::backup(&path)?
        {
            ui::info(format!("copia de seguridad: {}", b.display()));
        }
        secrets.write_atomic(&path)?;
    } else {
        ui::ok("secretos ya configurados (no se cambian)");
    }
    Ok(())
}

pub fn slugify(name: &str) -> String {
    let mut s = String::new();
    for c in name.to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            s.push(c);
        } else if !s.ends_with('-') && !s.is_empty() {
            s.push('-');
        }
    }
    let s = s.trim_end_matches('-').chars().take(60).collect::<String>();
    if s.is_empty() { "org".into() } else { s }
}

async fn ensure_org(pool: &PgPool, args: &SetupArgs, interactive: bool) -> anyhow::Result<String> {
    let orgs: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM organizations ORDER BY created_at")
            .fetch_all(pool)
            .await?;
    if let Some((id, name)) = orgs.first() {
        if orgs.len() > 1 {
            ui::warn(format!(
                "hay {} organizaciones; se usa la primera",
                orgs.len()
            ));
        }
        ui::ok(format!("organización: {name}"));
        return Ok(id.clone());
    }
    let name = match &args.org_name {
        Some(n) => n.trim().to_string(),
        None if interactive => dialoguer::Input::<String>::new()
            .with_prompt("Nombre de la organización")
            .interact_text()?
            .trim()
            .to_string(),
        None => "Mi organización".to_string(),
    };
    if name.is_empty() || name.chars().count() > 200 {
        bail!("nombre de organización inválido (1 a 200 caracteres)");
    }
    let id: String =
        sqlx::query_scalar("INSERT INTO organizations (name, slug) VALUES ($1, $2) RETURNING id")
            .bind(&name)
            .bind(slugify(&name))
            .fetch_one(pool)
            .await?;
    ui::ok(format!("organización creada: {name}"));
    Ok(id)
}

async fn ensure_admin(
    pool: &PgPool,
    org_id: &str,
    args: &SetupArgs,
    interactive: bool,
) -> anyhow::Result<Option<String>> {
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT email::text FROM users WHERE org_id = $1 AND role = 'ADMIN' AND disabled_at IS NULL
         AND NOT is_service ORDER BY created_at LIMIT 1",
    )
    .bind(org_id)
    .fetch_optional(pool)
    .await?;
    if let Some(email) = &existing
        && !args.add_admin
    {
        ui::ok(format!(
            "ya existe un administrador ({email}); no se crea otro"
        ));
        ui::hint("Para crear otro: kimeku setup --add-admin (o kimeku user create --role ADMIN)");
        return Ok(None);
    }

    let email = match &args.admin_email {
        Some(e) => validate_email(e)?,
        None if interactive => {
            let e: String = dialoguer::Input::new()
                .with_prompt("Email del administrador")
                .validate_with(|s: &String| {
                    validate_email(s).map(|_| ()).map_err(|e| e.to_string())
                })
                .interact_text()?;
            validate_email(&e)?
        }
        None => bail!(
            "falta el email del administrador: usa --admin-email (o KIMEKU_SETUP_ADMIN_EMAIL)"
        ),
    };
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE org_id = $1 AND email = $2)")
            .bind(org_id)
            .bind(&email)
            .fetch_one(pool)
            .await?;
    if taken {
        bail!("ya existe un usuario con el email {email}");
    }
    let name = match &args.admin_name {
        Some(n) => n.trim().to_string(),
        None if interactive => dialoguer::Input::<String>::new()
            .with_prompt("Nombre del administrador")
            .default("Administrador".into())
            .interact_text()?
            .trim()
            .to_string(),
        None => "Administrador".to_string(),
    };
    if name.is_empty() || name.chars().count() > 200 {
        bail!("nombre inválido (1 a 200 caracteres)");
    }

    let (password, generated) = if interactive {
        (
            super::read_new_password(false, "Contraseña del administrador")?,
            false,
        )
    } else {
        (
            Zeroizing::new(generate_secret(24, SecretFormat::Base64Url)),
            true,
        )
    };
    let hash = kimeku_core::password::hash_password(&password)?;

    let mut tx = pool.begin().await?;
    let user_id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, password_hash, role) VALUES ($1, $2, $3, $4, 'ADMIN') RETURNING id",
    )
    .bind(org_id)
    .bind(&name)
    .bind(&email)
    .bind(&hash)
    .fetch_one(&mut *tx)
    .await?;
    kimeku_server::activity::record_system(
        &mut tx,
        org_id,
        kimeku_server::activity::Entry {
            entity_type: "user",
            entity_id: &user_id,
            action: "created",
            before: None,
            after: Some(serde_json::json!({ "email": email, "name": name, "role": "ADMIN" })),
            reason: Some("kimeku setup"),
        },
    )
    .await?;
    tx.commit().await?;
    ui::ok(format!("administrador creado: {email}"));
    if generated {
        Ok(Some(format!(
            "\n  Contraseña del administrador (se muestra UNA sola vez; cámbiala al entrar):\n\n      {}\n",
            password.as_str()
        )))
    } else {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug() {
        assert_eq!(slugify("Devitz Perú S.A.C."), "devitz-peru-s-a-c");
        assert_eq!(slugify("  ñandú  "), "nandu");
        assert_eq!(slugify("!!!"), "org");
    }
}
