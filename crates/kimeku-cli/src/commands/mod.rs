//! Implementación de los comandos (un archivo por comando).

pub mod apikey;
pub mod db;
pub mod doctor;
pub mod init;
pub mod migrate_v0;
pub mod openapi;
pub mod pg;
pub mod secrets;
pub mod service;
pub mod setup;
pub mod show_config;
pub mod start;
pub mod system;
pub mod ui;
pub mod user;
pub mod vapid;

use std::io::{BufRead, IsTerminal};
use std::path::{Path, PathBuf};

use anyhow::{Context, bail};
use kimeku_core::Config;
use kimeku_core::config::{CONFIG_FILE, SECRETS_FILE};
use kimeku_core::secrets_file;
use sqlx::PgPool;
use zeroize::Zeroizing;

use crate::cli::{Cli, Command, SecretsCommand};

/// Contexto común de los comandos.
pub struct Ctx {
    /// Directorio de instalación (kimeku.toml + secrets.env).
    pub dir: PathBuf,
    pub json: bool,
}

impl Ctx {
    pub fn config_path(&self) -> PathBuf {
        self.dir.join(CONFIG_FILE)
    }

    pub fn secrets_path(&self) -> PathBuf {
        self.dir.join(SECRETS_FILE)
    }

    /// Carga la configuración. Falla si secrets.env tiene permisos inseguros.
    pub fn load_config(&self) -> anyhow::Result<Config> {
        secrets_file::check_permissions(&self.secrets_path())?;
        Config::load(&self.dir).context("no se pudo cargar la configuración")
    }

    /// Ruta absoluta (o relativa al directorio de instalación) del directorio de datos.
    pub fn data_dir(&self, cfg: &Config) -> PathBuf {
        resolve(&self.dir, &cfg.data_dir)
    }

    /// Conecta con las credenciales configuradas (pocas conexiones).
    pub async fn connect(&self, cfg: &Config) -> anyhow::Result<PgPool> {
        kimeku_core::db::connect_small(&cfg.database_url())
            .await
            .with_context(|| format!("no se pudo conectar a PostgreSQL ({})", pg::db_display(cfg)))
    }

    /// Carga la configuración y conecta.
    pub async fn config_and_pool(&self) -> anyhow::Result<(Config, PgPool)> {
        let cfg = self.load_config()?;
        let pool = self.connect(&cfg).await?;
        Ok((cfg, pool))
    }
}

pub fn resolve(base: &Path, p: &Path) -> PathBuf {
    if p.is_absolute() {
        p.to_path_buf()
    } else {
        base.join(p.strip_prefix(".").unwrap_or(p))
    }
}

/// ¿La variable de entorno está definida? (gana sobre secrets.env)
pub fn env_set(key: &str) -> bool {
    std::env::var_os(key).is_some_and(|v| !v.is_empty())
}

/// Organización única de la instalación (single-tenant).
pub async fn single_org(pool: &PgPool) -> anyhow::Result<(String, String)> {
    let orgs: Vec<(String, String)> =
        sqlx::query_as("SELECT id, name FROM organizations ORDER BY created_at LIMIT 2")
            .fetch_all(pool)
            .await?;
    match orgs.len() {
        0 => bail!("no hay ninguna organización: ejecuta primero `kimeku setup`"),
        1 => Ok(orgs.into_iter().next().expect("una")),
        _ => bail!("hay varias organizaciones; este comando solo admite instalaciones con una"),
    }
}

/// Lee una contraseña: de stdin (una línea) o con un prompt oculto pedido dos veces.
pub fn read_new_password(from_stdin: bool, prompt: &str) -> anyhow::Result<Zeroizing<String>> {
    let min = kimeku_core::password::MIN_PASSWORD_LEN;
    let pw = Zeroizing::new(if from_stdin {
        let mut line = Zeroizing::new(String::new());
        std::io::stdin().lock().read_line(&mut line)?;
        line.trim_end_matches(['\n', '\r']).to_string()
    } else {
        if !std::io::stdin().is_terminal() {
            bail!("no hay terminal para pedir la contraseña: usa --password-stdin");
        }
        dialoguer::Password::new()
            .with_prompt(prompt)
            .with_confirmation("Repite la contraseña", "Las contraseñas no coinciden")
            .validate_with(|s: &String| -> Result<(), String> {
                if s.chars().count() < min {
                    Err(format!("mínimo {min} caracteres"))
                } else {
                    Ok(())
                }
            })
            .interact()?
    });
    if pw.chars().count() < min {
        bail!("la contraseña debe tener al menos {min} caracteres");
    }
    if pw.chars().count() > 1024 {
        bail!("la contraseña es demasiado larga (máximo 1024 caracteres)");
    }
    Ok(pw)
}

/// Valida un email de forma básica (el servidor aplica la misma regla).
pub fn validate_email(email: &str) -> anyhow::Result<String> {
    let e = email.trim().to_lowercase();
    let valid = e.len() <= 254
        && e.split_once('@').is_some_and(|(local, domain)| {
            !local.is_empty()
                && domain.contains('.')
                && !domain.starts_with('.')
                && !domain.ends_with('.')
                && !e.chars().any(|c| c.is_whitespace() || c.is_control())
        });
    if !valid {
        bail!("email inválido: {email}");
    }
    Ok(e)
}

pub async fn run(cli: Cli) -> anyhow::Result<()> {
    ui::set_json(cli.json);
    let ctx = Ctx {
        dir: cli.dir,
        json: cli.json,
    };
    match cli.command {
        Command::Setup(args) => setup::run(&ctx, args).await,
        Command::Init(args) => init::run(&ctx, args),
        Command::Doctor => doctor::run(&ctx).await,
        Command::Start(args) => start::run(&ctx, args).await,
        Command::Db(c) => db::run(&ctx, c).await,
        Command::Secrets(SecretsCommand::Generate { length, format }) => {
            secrets::generate(length, format)
        }
        Command::Secrets(c) => secrets::run(&ctx, c).await,
        Command::ApiKey(c) => apikey::run(&ctx, c).await,
        Command::User(c) => user::run(&ctx, c).await,
        Command::Vapid(c) => vapid::run(&ctx, c),
        Command::Service(c) => service::run(&ctx, c),
        Command::MigrateFromV0(args) => migrate_v0::run(&ctx, args).await,
        Command::Config => show_config::run(&ctx),
        Command::Completions { shell } => {
            let mut cmd = <Cli as clap::CommandFactory>::command();
            clap_complete::generate(shell, &mut cmd, "kimeku", &mut std::io::stdout());
            Ok(())
        }
        Command::Openapi => openapi::run(),
    }
}
