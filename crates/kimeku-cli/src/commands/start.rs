//! `kimeku start`: valida requisitos y arranca el servidor.

use anyhow::{Context, bail};
use kimeku_core::secrets_file;
use tracing_subscriber::EnvFilter;

use super::system::{self, PortStatus};
use super::{Ctx, ui};
use crate::cli::StartArgs;

pub async fn run(ctx: &Ctx, args: StartArgs) -> anyhow::Result<()> {
    system::require_linux("kimeku start")?;
    // secrets.env con permisos seguros
    secrets_file::check_permissions(&ctx.secrets_path())?;
    let mut cfg = ctx.load_config()?;

    // Secretos obligatorios
    if let Err(e) = cfg.session_keyring() {
        bail!("{e}. Ejecuta `kimeku setup` o `kimeku doctor`");
    }
    if let Err(e) = cfg.keyring() {
        bail!("{e}. Ejecuta `kimeku setup` o `kimeku doctor`");
    }

    // Directorio de datos (relativo al directorio de instalación)
    let data_dir = ctx.data_dir(&cfg);
    system::ensure_dir(&data_dir).with_context(|| {
        format!(
            "no se pudo crear el directorio de datos {}",
            data_dir.display()
        )
    })?;
    if let Err(e) = system::check_writable(&data_dir) {
        bail!("{e}");
    }
    cfg.data_dir = std::fs::canonicalize(&data_dir).unwrap_or(data_dir);

    if let Some(w) = system::listen_port_mismatch(&cfg.public_url, cfg.port) {
        ui::warn(format!(
            "{w}: haz que coincidan `public_url` y `port` en kimeku.toml"
        ));
    }
    match system::port_status(&cfg.host, cfg.port).await {
        PortStatus::Free => {}
        PortStatus::Kimeku(v) => bail!(
            "Kimeku {v} ya está corriendo en {}:{} (¿servicio systemd? kimeku service status)",
            cfg.host,
            cfg.port
        ),
        PortStatus::Busy => bail!("el puerto {}:{} está ocupado", cfg.host, cfg.port),
        PortStatus::Error(e) => bail!("no se puede escuchar en {}:{}: {e}", cfg.host, cfg.port),
    }

    let pool = kimeku_core::db::connect(&cfg).await.with_context(|| {
        format!(
            "no se pudo conectar a PostgreSQL ({})",
            super::pg::db_display(&cfg)
        )
    })?;

    let pf = kimeku_core::db::preflight(&pool).await?;
    if pf.has_errors() {
        for c in pf
            .checks
            .iter()
            .filter(|c| c.level != kimeku_core::db::CheckLevel::Ok)
        {
            ui::check(c);
        }
        bail!("PostgreSQL no cumple los requisitos; el servidor no arranca (ver kimeku doctor)");
    }

    let pending = kimeku_core::db::pending_migrations(&pool).await?;
    if pending > 0 {
        if !args.migrate {
            bail!(
                "hay {pending} migración(es) pendiente(s). Haz un respaldo y aplícalas:\n  \
                 kimeku db backup\n  kimeku db migrate\n\
                 o arranca con: kimeku start --migrate"
            );
        }
        eprintln!("aplicando {pending} migración(es)…");
        kimeku_core::db::migrate(&pool).await?;
    }

    init_tracing(&cfg.log_format);
    for c in pf
        .checks
        .iter()
        .filter(|c| c.level == kimeku_core::db::CheckLevel::Warn)
    {
        tracing::warn!(check = %c.name, detail = %c.detail, "requisito con advertencia");
    }
    let state = kimeku_server::AppState::new(pool, cfg)?;
    kimeku_server::serve(state).await
}

fn init_tracing(format: &str) {
    let filter = EnvFilter::try_from_env("KIMEKU_LOG")
        .or_else(|_| EnvFilter::try_from_default_env())
        .unwrap_or_else(|_| EnvFilter::new("info,sqlx=warn"));
    let ansi = std::io::IsTerminal::is_terminal(&std::io::stdout())
        && std::env::var_os("NO_COLOR").is_none();
    let builder = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(ansi);
    let _ = if format == "json" {
        builder.json().try_init()
    } else {
        builder.try_init()
    };
}
