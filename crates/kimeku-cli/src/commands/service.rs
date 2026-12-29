//! `kimeku service`: unidad systemd con aislamiento (hardening).

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::process::Command as Proc;

use anyhow::{Context, bail};

use super::{Ctx, system, ui};
use crate::cli::ServiceCommand;

pub const UNIT_PATH: &str = "/etc/systemd/system/kimeku.service";
const UNIT_NAME: &str = "kimeku";

/// Datos para generar la unidad.
#[derive(Debug, Clone)]
pub struct UnitParams {
    pub user: String,
    pub group: String,
    pub exe: PathBuf,
    pub dir: PathBuf,
    pub data_dir: PathBuf,
}

/// Rechaza rutas que systemd interpretaría de forma especial.
fn safe_path(what: &str, p: &Path) -> anyhow::Result<String> {
    let s = p
        .to_str()
        .with_context(|| format!("{what}: ruta no UTF-8"))?;
    if !p.is_absolute()
        || s.chars().any(|c| {
            c.is_whitespace() || c.is_control() || matches!(c, '"' | '\'' | '\\' | '%' | '$' | ';')
        })
    {
        bail!(
            "{what}: la ruta '{s}' no es absoluta o contiene caracteres no admitidos (espacios, comillas, %, $, \\, ;)"
        );
    }
    Ok(s.to_string())
}

fn valid_user(u: &str) -> bool {
    !u.is_empty()
        && u.len() <= 32
        && u.chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
        && !u.starts_with('-')
}

/// Texto de la unidad systemd.
pub fn render_unit(p: &UnitParams) -> anyhow::Result<String> {
    if !valid_user(&p.user) || !valid_user(&p.group) {
        bail!("usuario o grupo inválido: {}:{}", p.user, p.group);
    }
    let exe = safe_path("ejecutable", &p.exe)?;
    let dir = safe_path("directorio de instalación", &p.dir)?;
    let data = safe_path("directorio de datos", &p.data_dir)?;
    let under_home = |s: &str| s.starts_with("/home/") || s.starts_with("/root/") || s == "/root";
    let protect_home = if under_home(&dir) || under_home(&data) {
        "read-only"
    } else {
        "yes"
    };
    let rw = if data.starts_with(&format!("{dir}/")) || data == dir {
        dir.clone()
    } else {
        format!("{dir} {data}")
    };
    Ok(format!(
        "# Generado por `kimeku service install`. Cambios: vuelve a ejecutar el comando.
[Unit]
Description=Kimeku (procesos, flujos y actividades con trazabilidad)
Documentation=https://github.com/devitzperu/kimeku
After=network-online.target postgresql.service
Wants=network-online.target

[Service]
Type=simple
User={user}
Group={group}
WorkingDirectory={dir}
ExecStart={exe} --dir {dir} start
Restart=on-failure
RestartSec=5s
TimeoutStopSec=30s
UMask=0077

# Aislamiento
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome={protect_home}
ReadWritePaths={rw}
PrivateTmp=yes
PrivateDevices=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectKernelLogs=yes
ProtectControlGroups=yes
ProtectClock=yes
ProtectHostname=yes
RestrictSUIDSGID=yes
RestrictRealtime=yes
RestrictNamespaces=yes
LockPersonality=yes
MemoryDenyWriteExecute=yes
SystemCallArchitectures=native
SystemCallFilter=@system-service
SystemCallErrorNumber=EPERM
ProtectProc=invisible
ProcSubset=pid
RemoveIPC=yes
RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX
CapabilityBoundingSet=
AmbientCapabilities=

[Install]
WantedBy=multi-user.target
",
        user = p.user,
        group = p.group,
    ))
}

fn is_root() -> bool {
    nix::unistd::geteuid().is_root()
}

fn require_root(cmd: &str) -> anyhow::Result<()> {
    if !is_root() {
        bail!("`{cmd}` necesita permisos de administrador: sudo kimeku {cmd}");
    }
    Ok(())
}

fn systemctl(args: &[&str]) -> anyhow::Result<()> {
    let status = Proc::new("systemctl")
        .args(args)
        .status()
        .context("no se pudo ejecutar systemctl (¿systemd disponible?)")?;
    if !status.success() {
        bail!("systemctl {} falló ({status})", args.join(" "));
    }
    Ok(())
}

pub fn run(ctx: &Ctx, cmd: ServiceCommand) -> anyhow::Result<()> {
    system::require_linux("kimeku service")?;
    match cmd {
        ServiceCommand::Install { user, unit_path } => install(ctx, &user, unit_path),
        ServiceCommand::Uninstall { unit_path } => uninstall(unit_path),
        ServiceCommand::Status => {
            if !Path::new(UNIT_PATH).exists() {
                ui::warn("el servicio no está instalado (sudo kimeku service install)");
                return Ok(());
            }
            // `systemctl status` devuelve ≠ 0 si el servicio está detenido: no es un error del comando.
            let _ = Proc::new("systemctl")
                .args(["status", UNIT_NAME, "--no-pager"])
                .status()
                .context("no se pudo ejecutar systemctl")?;
            Ok(())
        }
        ServiceCommand::Restart => {
            require_root("service restart")?;
            if !Path::new(UNIT_PATH).exists() {
                bail!("el servicio no está instalado (sudo kimeku service install)");
            }
            systemctl(&["restart", UNIT_NAME])?;
            ui::ok("servicio reiniciado");
            Ok(())
        }
    }
}

fn install(ctx: &Ctx, user: &str, unit_path: Option<PathBuf>) -> anyhow::Result<()> {
    require_root("service install")?;
    let test_mode = unit_path.is_some();
    let target = unit_path.unwrap_or_else(|| PathBuf::from(UNIT_PATH));

    let Some(u) = nix::unistd::User::from_name(user)? else {
        bail!(
            "el usuario del sistema '{user}' no existe. Créalo con:\n  sudo useradd --system --home-dir {} --shell /usr/sbin/nologin {user}",
            ctx.dir.display()
        );
    };
    if u.uid.is_root() {
        bail!("no ejecutes Kimeku como root: usa un usuario dedicado (p. ej. --user kimeku)");
    }
    let group = nix::unistd::Group::from_gid(u.gid)?
        .map(|g| g.name)
        .unwrap_or_else(|| user.to_string());

    let dir = std::fs::canonicalize(&ctx.dir)
        .with_context(|| format!("no existe el directorio {}", ctx.dir.display()))?;
    let ctx_abs = Ctx {
        dir: dir.clone(),
        json: ctx.json,
    };
    let cfg = ctx_abs.load_config()?;
    if cfg.port < 1024 {
        bail!(
            "el puerto {} requiere privilegios; usa un puerto >= 1024 detrás de un proxy (nginx, Caddy)",
            cfg.port
        );
    }
    let data_dir = ctx_abs.data_dir(&cfg);
    system::ensure_dir(&data_dir)?;
    let data_dir = std::fs::canonicalize(&data_dir)?;

    // El usuario del servicio debe poder leer secrets.env y escribir en los directorios.
    let secrets = ctx_abs.secrets_path();
    let mut problems = Vec::new();
    match std::fs::metadata(&secrets) {
        Ok(m) if m.uid() != u.uid.as_raw() => problems.push(format!(
            "secrets.env no pertenece a {user}: sudo chown {user}:{group} {}",
            secrets.display()
        )),
        Ok(_) => {}
        Err(_) => problems.push(format!(
            "no existe {} (ejecuta kimeku setup primero)",
            secrets.display()
        )),
    }
    for d in [&dir, &data_dir] {
        if let Ok(m) = std::fs::metadata(d)
            && m.uid() != u.uid.as_raw()
        {
            problems.push(format!(
                "{} no pertenece a {user}: sudo chown -R {user}:{group} {}",
                d.display(),
                d.display()
            ));
        }
    }
    if !problems.is_empty() && !test_mode {
        for p in &problems {
            ui::fail(p);
        }
        bail!("corrige los permisos y vuelve a ejecutar sudo kimeku service install");
    }

    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .context("no se pudo determinar la ruta del ejecutable")?;
    let unit = render_unit(&UnitParams {
        user: user.to_string(),
        group,
        exe,
        dir,
        data_dir,
    })?;
    std::fs::write(&target, unit)
        .with_context(|| format!("no se pudo escribir {}", target.display()))?;
    ui::ok(format!("unidad escrita en {}", target.display()));
    if test_mode {
        return Ok(());
    }
    systemctl(&["daemon-reload"])?;
    systemctl(&["enable", "--now", UNIT_NAME])?;
    ui::ok("servicio habilitado y arrancado");
    ui::info("Estado: kimeku service status   ·   Logs: journalctl -u kimeku -f");
    Ok(())
}

fn uninstall(unit_path: Option<PathBuf>) -> anyhow::Result<()> {
    require_root("service uninstall")?;
    let test_mode = unit_path.is_some();
    let target = unit_path.unwrap_or_else(|| PathBuf::from(UNIT_PATH));
    if !target.exists() {
        ui::warn("el servicio no está instalado");
        return Ok(());
    }
    if !test_mode {
        let _ = systemctl(&["disable", "--now", UNIT_NAME]);
    }
    std::fs::remove_file(&target)
        .with_context(|| format!("no se pudo borrar {}", target.display()))?;
    if !test_mode {
        systemctl(&["daemon-reload"])?;
    }
    ui::ok("servicio eliminado (los datos y la configuración se conservan)");
    Ok(())
}

/// Para `secrets rotate --restart`: reinicia si la unidad existe; si no, da instrucciones.
pub fn restart_if_installed() -> anyhow::Result<()> {
    if !Path::new(UNIT_PATH).exists() {
        ui::info("no hay servicio systemd instalado: reinicia el proceso de `kimeku start` a mano");
        return Ok(());
    }
    if !is_root() {
        ui::warn("para reiniciar el servicio hacen falta permisos: sudo systemctl restart kimeku");
        return Ok(());
    }
    systemctl(&["restart", UNIT_NAME])?;
    ui::ok("servicio kimeku reiniciado");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn params() -> UnitParams {
        UnitParams {
            user: "kimeku".into(),
            group: "kimeku".into(),
            exe: "/usr/local/bin/kimeku".into(),
            dir: "/srv/kimeku".into(),
            data_dir: "/srv/kimeku/data".into(),
        }
    }

    #[test]
    fn unit_has_hardening() {
        let u = render_unit(&params()).unwrap();
        for line in [
            "User=kimeku",
            "WorkingDirectory=/srv/kimeku",
            "ExecStart=/usr/local/bin/kimeku --dir /srv/kimeku start",
            "Restart=on-failure",
            "NoNewPrivileges=yes",
            "ProtectSystem=strict",
            "ProtectHome=yes",
            "ReadWritePaths=/srv/kimeku\n",
            "PrivateTmp=yes",
            "ProtectKernelTunables=yes",
            "ProtectKernelModules=yes",
            "RestrictSUIDSGID=yes",
            "LockPersonality=yes",
            "SystemCallFilter=@system-service\n",
            "SystemCallArchitectures=native\n",
            "ProtectProc=invisible\n",
            "ProcSubset=pid\n",
            "RemoveIPC=yes\n",
            "RestrictNamespaces=yes\n",
            "RestrictRealtime=yes\n",
            "MemoryDenyWriteExecute=yes\n",
            "UMask=0077\n",
            "CapabilityBoundingSet=\n",
            "AmbientCapabilities=\n",
        ] {
            assert!(u.contains(line), "falta {line:?}");
        }
    }

    #[test]
    fn unit_paths_outside_and_home() {
        let mut p = params();
        p.data_dir = "/var/lib/kimeku".into();
        assert!(
            render_unit(&p)
                .unwrap()
                .contains("ReadWritePaths=/srv/kimeku /var/lib/kimeku\n")
        );
        p.dir = "/home/ana/kimeku".into();
        assert!(render_unit(&p).unwrap().contains("ProtectHome=read-only"));
        p.dir = "/srv/con espacio".into();
        assert!(render_unit(&p).is_err());
        let mut p = params();
        p.user = "root;rm".into();
        assert!(render_unit(&p).is_err());
        let mut p = params();
        p.exe = "relativo/kimeku".into();
        assert!(render_unit(&p).is_err());
    }

    #[test]
    fn install_writes_to_injected_path() {
        if !is_root() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let ctx = Ctx {
            dir: dir.path().to_path_buf(),
            json: false,
        };
        std::fs::write(ctx.config_path(), "port = 4555\n").unwrap();
        let unit = dir.path().join("kimeku.service");
        // usuario inexistente: error claro
        assert!(install(&ctx, "kimeku-no-existe-xyz", Some(unit.clone())).is_err());
        // `nobody` existe en cualquier Linux
        install(&ctx, "nobody", Some(unit.clone())).unwrap();
        let text = std::fs::read_to_string(&unit).unwrap();
        assert!(text.contains("User=nobody"));
        assert!(text.contains(&format!(
            "ReadWritePaths={}",
            std::fs::canonicalize(dir.path()).unwrap().display()
        )));
        uninstall(Some(unit.clone())).unwrap();
        assert!(!unit.exists());
    }
}
