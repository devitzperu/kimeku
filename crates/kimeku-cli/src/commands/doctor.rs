//! `kimeku doctor`: diagnóstico completo. Código de salida ≠ 0 si hay errores.

use anyhow::bail;
use kimeku_core::Config;
use kimeku_core::config::SECRETS_FILE;
use kimeku_core::db::{Check, CheckLevel};
use kimeku_core::secrets_file;
use serde::Serialize;

use super::system::{self, PortStatus};
use super::ui::{self, ck_err, ck_ok, ck_warn};
use super::{Ctx, service};

#[derive(Serialize)]
struct Section {
    name: &'static str,
    checks: Vec<Check>,
}

#[derive(Serialize)]
struct Report {
    version: &'static str,
    sections: Vec<Section>,
    errors: usize,
    warnings: usize,
}

pub async fn run(ctx: &Ctx) -> anyhow::Result<()> {
    let sections = collect(ctx).await;
    let count = |lvl: CheckLevel| {
        sections
            .iter()
            .flat_map(|s| &s.checks)
            .filter(|c| c.level == lvl)
            .count()
    };
    let report = Report {
        version: kimeku_core::VERSION,
        errors: count(CheckLevel::Error),
        warnings: count(CheckLevel::Warn),
        sections,
    };
    if ctx.json {
        ui::print_json(&report)?;
    } else {
        ui::title(&format!("Kimeku {} · diagnóstico", kimeku_core::VERSION));
        for s in &report.sections {
            ui::section(s.name);
            for c in &s.checks {
                ui::check(c);
            }
        }
        println!();
        println!(
            "Resumen: {} error(es), {} advertencia(s)",
            report.errors, report.warnings
        );
    }
    if report.errors > 0 {
        bail!("doctor encontró {} error(es)", report.errors);
    }
    Ok(())
}

async fn collect(ctx: &Ctx) -> Vec<Section> {
    let mut out = Vec::new();

    // Sistema
    let mut sys = Vec::new();
    if system::is_linux() {
        sys.push(ck_ok("os", "Linux"));
    } else {
        sys.push(ck_err(
            "os",
            format!("{} no soportado", std::env::consts::OS),
            "Kimeku solo se soporta en Linux por ahora",
        ));
    }
    match system::check_writable(&ctx.dir) {
        Ok(()) => sys.push(ck_ok(
            "install_dir",
            format!("{} (escritura OK)", ctx.dir.display()),
        )),
        Err(e) => sys.push(ck_err(
            "install_dir",
            e,
            "Revisa el propietario y permisos del directorio",
        )),
    }
    out.push(Section {
        name: "Sistema",
        checks: sys,
    });

    // Configuración
    let mut conf = Vec::new();
    let secrets_path = ctx.secrets_path();
    match secrets_file::check_permissions(&secrets_path) {
        Ok(true) => conf.push(ck_ok(
            "secrets_file",
            format!("{SECRETS_FILE} con permisos 0600"),
        )),
        Ok(false) => conf.push(ck_warn(
            "secrets_file",
            format!("no existe {}", secrets_path.display()),
            "kimeku setup o kimeku init lo crean (o define los secretos como variables de entorno)",
        )),
        Err(e) => conf.push(ck_err(
            "secrets_file",
            e.to_string(),
            "chmod 600 secrets.env",
        )),
    }
    if !ctx.config_path().exists() {
        conf.push(ck_warn(
            "config_file",
            format!("no existe {}", ctx.config_path().display()),
            "kimeku setup lo crea; mientras tanto se usan valores por defecto",
        ));
    }
    let cfg = match Config::load(&ctx.dir) {
        Ok(c) => {
            conf.push(ck_ok("config", "configuración válida"));
            Some(c)
        }
        Err(e) => {
            conf.push(ck_err(
                "config",
                e.to_string(),
                "Corrige kimeku.toml / secrets.env",
            ));
            None
        }
    };
    if let Some(cfg) = &cfg {
        if cfg.is_https() {
            conf.push(ck_ok("public_url", cfg.public_url.clone()));
        } else {
            conf.push(ck_warn(
                "public_url",
                format!("{} (sin https: cookies no Secure)", cfg.public_url),
                "En producción usa https:// detrás de un proxy con TLS",
            ));
        }
        if let Some(w) = system::listen_port_mismatch(&cfg.public_url, cfg.port) {
            conf.push(ck_warn(
                "public_url",
                w,
                "Haz que coincidan `public_url` y `port` en kimeku.toml",
            ));
        }
        let data_dir = ctx.data_dir(cfg);
        match system::check_writable(&data_dir) {
            Ok(()) => {
                let free = system::free_disk_mb(&data_dir);
                match free {
                    Some(mb) if mb < 1024 => conf.push(ck_warn(
                        "data_dir",
                        format!("{} (solo {mb} MB libres)", data_dir.display()),
                        "Libera espacio o mueve data_dir a un disco con más espacio",
                    )),
                    Some(mb) => conf.push(ck_ok(
                        "data_dir",
                        format!("{} ({mb} MB libres)", data_dir.display()),
                    )),
                    None => conf.push(ck_ok("data_dir", data_dir.display().to_string())),
                }
            }
            Err(e) => conf.push(ck_err(
                "data_dir",
                e,
                "kimeku setup lo crea; revisa permisos",
            )),
        }
        match system::port_status(&cfg.host, cfg.port).await {
            PortStatus::Free => {
                conf.push(ck_ok("port", format!("{}:{} libre", cfg.host, cfg.port)))
            }
            PortStatus::Kimeku(v) => conf.push(ck_ok(
                "port",
                format!("Kimeku {v} en marcha en {}:{}", cfg.host, cfg.port),
            )),
            PortStatus::Busy => conf.push(ck_err(
                "port",
                format!("{}:{} ocupado por otro programa", cfg.host, cfg.port),
                "Cambia `port` en kimeku.toml o libera el puerto",
            )),
            PortStatus::Error(e) => conf.push(ck_err("port", e, "Revisa `host` en kimeku.toml")),
        }
    }
    out.push(Section {
        name: "Configuración",
        checks: conf,
    });

    let Some(cfg) = cfg else {
        return out;
    };

    // Secretos
    out.push(Section {
        name: "Secretos",
        checks: secret_checks(&cfg),
    });

    // PostgreSQL
    let mut pgc = Vec::new();
    match kimeku_core::db::connect_small(&cfg.database_url()).await {
        Err(e) => pgc.push(ck_err(
            "connection",
            format!("{}: {e}", super::pg::db_display(&cfg)),
            "Comprueba que PostgreSQL esté en marcha, la contraseña y pg_hba.conf (o ejecuta kimeku setup)",
        )),
        Ok(pool) => {
            pgc.push(ck_ok("connection", super::pg::db_display(&cfg)));
            match kimeku_core::db::preflight(&pool).await {
                Ok(pf) => pgc.extend(pf.checks),
                Err(e) => pgc.push(ck_err("preflight", e.to_string(), "")),
            }
            match kimeku_core::db::pending_migrations(&pool).await {
                Ok(0) => pgc.push(ck_ok("migrations", "esquema al día")),
                Ok(n) => pgc.push(ck_err(
                    "migrations",
                    format!("{n} migración(es) pendiente(s)"),
                    "kimeku db backup && kimeku db migrate (o kimeku start --migrate)",
                )),
                Err(e) => pgc.push(ck_err("migrations", e.to_string(), "")),
            }
            if let Ok(ring) = cfg.keyring()
                && let Ok(n) = count_needs_reencrypt(&pool, &ring).await
            {
                if n > 0 {
                    pgc.push(ck_warn(
                        "reencrypt",
                        format!("{n} valor(es) cifrado(s) con claves anteriores"),
                        "kimeku secrets reencrypt",
                    ));
                } else {
                    pgc.push(ck_ok("reencrypt", "datos cifrados con la clave activa"));
                }
            }
            match sqlx::query_scalar::<_, i64>(
                "SELECT count(*) FROM users WHERE role = 'ADMIN' AND disabled_at IS NULL",
            )
            .fetch_one(&pool)
            .await
            {
                Ok(0) => pgc.push(ck_warn(
                    "admin",
                    "no hay ningún administrador",
                    "kimeku setup o kimeku user create --role ADMIN",
                )),
                Ok(n) => pgc.push(ck_ok("admin", format!("{n} administrador(es)"))),
                Err(_) => {}
            }
            pool.close().await;
        }
    }
    out.push(Section {
        name: "PostgreSQL",
        checks: pgc,
    });

    // Integraciones
    out.push(Section {
        name: "Integraciones",
        checks: integration_checks(&cfg),
    });

    // Servicio
    let mut svc = Vec::new();
    if std::path::Path::new(service::UNIT_PATH).exists() {
        svc.push(ck_ok(
            "systemd",
            format!("unidad instalada en {}", service::UNIT_PATH),
        ));
    } else {
        svc.push(ck_warn(
            "systemd",
            "servicio no instalado",
            "sudo kimeku service install --user <usuario>",
        ));
    }
    out.push(Section {
        name: "Servicio",
        checks: svc,
    });
    out
}

fn secret_checks(cfg: &Config) -> Vec<Check> {
    let mut v = Vec::new();
    match cfg.session_keyring() {
        Ok(ring) => {
            let weak = ring.iter().filter(|(_, s)| s.len() < 128).count();
            if weak > 0 {
                v.push(ck_warn(
                    "session_keys",
                    format!(
                        "{} clave(s), {weak} con menos de 128 caracteres",
                        ring.len()
                    ),
                    "kimeku secrets rotate session",
                ));
            } else {
                v.push(ck_ok(
                    "session_keys",
                    format!("{} clave(s), activa {}", ring.len(), ring[0].0),
                ));
            }
        }
        Err(e) => v.push(ck_err(
            "session_keys",
            e.to_string(),
            "kimeku secrets rotate session --force",
        )),
    }
    match cfg.keyring() {
        Ok(k) => v.push(ck_ok(
            "encryption_keys",
            format!("activa {}", k.active_kid().unwrap_or("?")),
        )),
        Err(e) => v.push(ck_err(
            "encryption_keys",
            e.to_string(),
            "kimeku secrets rotate encryption",
        )),
    }
    if let Ok(raw) =
        kimeku_core::config::parse_keyring(cfg.encryption_keys.as_deref().unwrap_or(""))
        && raw.len() > 1
    {
        v.push(ck_warn(
            "encryption_keys_old",
            format!("{} clave(s) anteriores en el llavero", raw.len() - 1),
            "kimeku secrets reencrypt (recifra y retira las claves viejas)",
        ));
    }
    if cfg
        .legacy_encryption_key
        .as_deref()
        .is_some_and(|s| !s.is_empty())
    {
        v.push(ck_warn(
            "legacy_encryption_key",
            "clave de la v0 presente",
            "kimeku secrets reencrypt (recifra los datos enc:v1 y la retira)",
        ));
    }
    let using_url = cfg
        .database_url
        .as_deref()
        .is_some_and(|u| !u.trim().is_empty());
    if !using_url {
        match cfg.db_password.as_deref() {
            None | Some("") => v.push(ck_err(
                "db_password",
                "falta KIMEKU_DB_PASSWORD",
                "kimeku setup --admin-url ... o ponla en secrets.env",
            )),
            Some(p) if p.len() < 16 => v.push(ck_warn(
                "db_password",
                format!("contraseña corta ({} caracteres)", p.len()),
                "kimeku secrets rotate database",
            )),
            Some(_) => v.push(ck_ok("db_password", "configurada")),
        }
    }
    v
}

fn integration_checks(cfg: &Config) -> Vec<Check> {
    let mut v = Vec::new();
    let set = |o: &Option<String>| o.as_deref().is_some_and(|s| !s.trim().is_empty());
    match (
        set(&cfg.vapid_public_key),
        set(&cfg.vapid_private_key),
        set(&cfg.vapid_subject),
    ) {
        (true, true, true) => v.push(ck_ok("vapid", "claves VAPID configuradas")),
        (false, false, _) => v.push(ck_warn(
            "vapid",
            "sin claves VAPID: las notificaciones push están desactivadas",
            "kimeku vapid generate",
        )),
        _ => v.push(ck_err(
            "vapid",
            "configuración VAPID incompleta",
            "kimeku vapid generate --force",
        )),
    }
    for (name, id, secret) in [
        ("github", &cfg.github_client_id, &cfg.github_client_secret),
        ("gitlab", &cfg.gitlab_client_id, &cfg.gitlab_client_secret),
    ] {
        match (set(id), set(secret)) {
            (true, true) => v.push(ck_ok(
                &format!("oauth_{name}"),
                format!(
                    "configurado (URL pública para el callback: {})",
                    cfg.public_url
                ),
            )),
            (false, false) => v.push(ck_ok(&format!("oauth_{name}"), "no configurado (opcional)")),
            _ => v.push(ck_err(
                &format!("oauth_{name}"),
                "falta el client id o el client secret",
                format!(
                    "Define KIMEKU_{0}_CLIENT_ID y KIMEKU_{0}_CLIENT_SECRET",
                    name.to_uppercase()
                ),
            )),
        }
    }
    v
}

/// Cuenta los valores cifrados que no usan la clave activa.
pub async fn count_needs_reencrypt(
    pool: &sqlx::PgPool,
    ring: &kimeku_core::crypto::Keyring,
) -> sqlx::Result<usize> {
    let rows: Vec<Option<String>> = sqlx::query_scalar(
        "SELECT access_token_enc FROM oauth_accounts
         UNION ALL SELECT refresh_token_enc FROM oauth_accounts
         UNION ALL SELECT webhook_secret_enc FROM repo_bindings",
    )
    .fetch_all(pool)
    .await?;
    Ok(rows
        .iter()
        .flatten()
        .filter(|v| {
            !v.is_empty()
                && (ring.needs_reencrypt(v) || !kimeku_core::crypto::Keyring::is_encrypted(v))
        })
        .count())
}
