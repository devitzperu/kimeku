//! `kimeku init`: escribe kimeku.toml y secrets.env (sin tocar la base de datos).

use std::path::Path;

use anyhow::{Context, bail};
use kimeku_core::Config;
use kimeku_core::crypto::{EncryptionKey, SecretFormat, generate_secret};
use kimeku_core::secrets_file::{self, SecretsFile};

use super::{Ctx, ui};
use crate::cli::{ConfigOverrides, InitArgs};

/// Aplica las opciones de línea de comandos sobre una configuración.
pub fn apply_overrides(cfg: &mut Config, o: &ConfigOverrides) {
    if let Some(v) = &o.public_url {
        cfg.public_url = v.trim_end_matches('/').to_string();
    }
    if let Some(v) = &o.host {
        cfg.host = v.clone();
    }
    if let Some(v) = o.port {
        cfg.port = v;
    } else if let Some(p) = o
        .public_url
        .as_deref()
        .and_then(super::system::loopback_port)
    {
        // `--public-url http://127.0.0.1:3917` sin `--port`: se escucha en ese puerto
        // (si no, la URL pública apuntaría a un puerto donde nadie escucha).
        cfg.port = p;
    }
    if let Some(v) = &o.db_host {
        cfg.db_host = v.clone();
    }
    if let Some(v) = o.db_port {
        cfg.db_port = v;
    }
    if let Some(v) = &o.db_user {
        cfg.db_user = v.clone();
    }
    if let Some(v) = &o.db_name {
        cfg.db_name = v.clone();
    }
    if let Some(v) = &o.data_dir {
        cfg.data_dir = v.clone();
    }
}

/// Diferencias entre las opciones y una configuración ya existente.
pub fn override_conflicts(cfg: &Config, o: &ConfigOverrides) -> Vec<String> {
    let mut out = Vec::new();
    let mut cmp = |name: &str, given: Option<String>, current: String| {
        if let Some(g) = given
            && g != current
        {
            out.push(format!(
                "{name}: kimeku.toml tiene '{current}', se pidió '{g}'"
            ));
        }
    };
    cmp(
        "public_url",
        o.public_url
            .as_ref()
            .map(|v| v.trim_end_matches('/').to_string()),
        cfg.public_url.clone(),
    );
    cmp("host", o.host.clone(), cfg.host.clone());
    cmp("port", o.port.map(|v| v.to_string()), cfg.port.to_string());
    cmp("db_host", o.db_host.clone(), cfg.db_host.clone());
    cmp(
        "db_port",
        o.db_port.map(|v| v.to_string()),
        cfg.db_port.to_string(),
    );
    cmp("db_user", o.db_user.clone(), cfg.db_user.clone());
    cmp("db_name", o.db_name.clone(), cfg.db_name.clone());
    cmp(
        "data_dir",
        o.data_dir.as_ref().map(|v| v.display().to_string()),
        cfg.data_dir.display().to_string(),
    );
    out
}

fn q(s: &str) -> String {
    // Las cadenas JSON son cadenas básicas TOML válidas.
    serde_json::to_string(s).expect("string")
}

/// kimeku.toml con los ajustes no secretos.
pub fn render_toml(cfg: &Config) -> String {
    format!(
        "# Kimeku: configuración (sin secretos; los secretos van en secrets.env con permisos 0600).\n\
         # Las variables de entorno KIMEKU_<CAMPO> tienen prioridad sobre este archivo.\n\
         \n\
         # URL pública (enlaces, OAuth, cookies seguras si es https)\n\
         public_url = {}\n\
         host = {}\n\
         port = {}\n\
         \n\
         # PostgreSQL (>= 18, recomendado 19). La contraseña está en secrets.env (KIMEKU_DB_PASSWORD).\n\
         db_host = {}\n\
         db_port = {}\n\
         db_user = {}\n\
         db_name = {}\n\
         # db_params = \"sslmode=require\"\n\
         \n\
         # Archivos subidos\n\
         data_dir = {}\n\
         max_upload_mb = {}\n\
         \n\
         # Registro abierto (por defecto solo por invitación)\n\
         open_signup = {}\n\
         # pretty | json\n\
         log_format = {}\n",
        q(&cfg.public_url),
        q(&cfg.host),
        cfg.port,
        q(&cfg.db_host),
        cfg.db_port,
        q(&cfg.db_user),
        q(&cfg.db_name),
        q(&cfg.data_dir.display().to_string()),
        cfg.max_upload_mb,
        cfg.open_signup,
        q(&cfg.log_format),
    )
}

pub fn write_toml(path: &Path, cfg: &Config) -> anyhow::Result<()> {
    std::fs::write(path, render_toml(cfg))
        .with_context(|| format!("no se pudo escribir {}", path.display()))
}

pub fn new_session_keyring() -> String {
    format!("s1:{}", generate_secret(128, SecretFormat::Hex))
}

pub fn new_encryption_keyring() -> String {
    format!("e1:{}", EncryptionKey::generate_b64())
}

pub fn secrets_header() -> SecretsFile {
    let mut f = SecretsFile::default();
    f.push_comment(
        "Kimeku: secretos (permisos 0600). No lo subas a git ni lo compartas.\n\
         Gestión: kimeku secrets list | rotate | reencrypt",
    );
    f
}

pub fn run(ctx: &Ctx, args: InitArgs) -> anyhow::Result<()> {
    let toml_path = ctx.config_path();
    let secrets_path = ctx.secrets_path();
    let existing: Vec<&Path> = [toml_path.as_path(), secrets_path.as_path()]
        .into_iter()
        .filter(|p| p.exists())
        .collect();
    if !existing.is_empty() && !args.force {
        bail!(
            "ya existe: {}. Usa --force para reemplazar (se guarda una copia .bak-<fecha>)",
            existing
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    super::system::ensure_dir(&ctx.dir)
        .with_context(|| format!("no se pudo crear {}", ctx.dir.display()))?;

    let mut cfg = Config::default();
    apply_overrides(&mut cfg, &args.cfg);
    cfg.validate()?;

    if toml_path.exists() {
        let b = secrets_file::backup(&toml_path)?.expect("existe");
        ui::info(format!("copia de seguridad: {}", b.display()));
    }
    write_toml(&toml_path, &cfg)?;
    ui::ok(format!("{} creado", toml_path.display()));

    if secrets_path.exists() {
        let b = secrets_file::backup(&secrets_path)?.expect("existe");
        ui::info(format!("copia de seguridad: {}", b.display()));
    }
    let mut secrets = secrets_header();
    secrets.set("KIMEKU_SESSION_KEYS", &new_session_keyring())?;
    secrets.set("KIMEKU_ENCRYPTION_KEYS", &new_encryption_keyring())?;
    secrets.write_atomic(&secrets_path)?;
    ui::ok(format!(
        "{} creado (0600) con llavero de sesiones y de cifrado",
        secrets_path.display()
    ));
    ui::info("Siguiente paso: kimeku setup (crea la base de datos, migra y crea el administrador)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toml_roundtrip_and_overrides() {
        let mut cfg = Config::default();
        apply_overrides(
            &mut cfg,
            &ConfigOverrides {
                public_url: Some("https://k.example.com/".into()),
                port: Some(4100),
                db_user: Some("kimeku_x".into()),
                data_dir: Some("/srv/k \"datos\"".into()),
                ..Default::default()
            },
        );
        let dir = tempfile::tempdir().unwrap();
        write_toml(&dir.path().join("kimeku.toml"), &cfg).unwrap();
        let loaded = Config::load(dir.path()).unwrap();
        assert_eq!(loaded.public_url, "https://k.example.com");
        assert_eq!(loaded.port, 4100);
        assert_eq!(loaded.db_user, "kimeku_x");
        assert_eq!(loaded.data_dir.display().to_string(), "/srv/k \"datos\"");
        assert!(override_conflicts(&loaded, &ConfigOverrides::default()).is_empty());
        let c = override_conflicts(
            &loaded,
            &ConfigOverrides {
                port: Some(1),
                ..Default::default()
            },
        );
        assert_eq!(c.len(), 1);
    }

    #[test]
    fn init_refuses_then_backs_up_with_force() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = Ctx {
            dir: dir.path().to_path_buf(),
            json: false,
        };
        let args = || InitArgs {
            force: false,
            cfg: ConfigOverrides::default(),
        };
        run(&ctx, args()).unwrap();
        let first = std::fs::read_to_string(ctx.secrets_path()).unwrap();
        assert!(run(&ctx, args()).is_err());
        run(
            &ctx,
            InitArgs {
                force: true,
                cfg: ConfigOverrides::default(),
            },
        )
        .unwrap();
        let baks: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.contains(".bak-"))
            .collect();
        assert_eq!(baks.len(), 2, "{baks:?}");
        assert_ne!(first, std::fs::read_to_string(ctx.secrets_path()).unwrap());
        let cfg = ctx.load_config().unwrap();
        assert_eq!(cfg.session_keyring().unwrap()[0].1.len(), 128);
        assert!(cfg.keyring().is_ok());
    }
}
