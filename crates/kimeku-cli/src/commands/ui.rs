//! Salida en terminal: pasos con ✔ / ⚠ / ✖ y pistas para corregir.

use std::io::IsTerminal;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use kimeku_core::db::{Check, CheckLevel};

static JSON: AtomicBool = AtomicBool::new(false);

/// Con `--json`, los mensajes van a stderr y stdout queda solo para el JSON.
pub fn set_json(on: bool) {
    JSON.store(on, Ordering::Relaxed);
}

fn out(line: String) {
    if JSON.load(Ordering::Relaxed) {
        eprintln!("{line}");
    } else {
        println!("{line}");
    }
}

fn color_enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::io::stdout().is_terminal()
            && !JSON.load(Ordering::Relaxed)
            && std::env::var_os("NO_COLOR").is_none()
    })
}

fn paint(code: &str, s: &str) -> String {
    if color_enabled() {
        format!("\x1b[{code}m{s}\x1b[0m")
    } else {
        s.to_string()
    }
}

pub fn title(s: &str) {
    out(paint("1", s));
}

pub fn section(s: &str) {
    out(String::new());
    out(paint("1;36", s));
}

pub fn ok(msg: impl AsRef<str>) {
    out(format!("  {} {}", paint("32", "✔"), msg.as_ref()));
}

pub fn warn(msg: impl AsRef<str>) {
    out(format!("  {} {}", paint("33", "⚠"), msg.as_ref()));
}

pub fn fail(msg: impl AsRef<str>) {
    out(format!("  {} {}", paint("31", "✖"), msg.as_ref()));
}

pub fn info(msg: impl AsRef<str>) {
    out(format!("  • {}", msg.as_ref()));
}

pub fn hint(msg: impl AsRef<str>) {
    for line in msg.as_ref().lines() {
        out(format!("      {}", paint("2", &format!("→ {line}"))));
    }
}

/// Imprime un chequeo con su nivel y su pista (si hay).
pub fn check(c: &Check) {
    let line = format!("{}: {}", c.name, c.detail);
    match c.level {
        CheckLevel::Ok => ok(line),
        CheckLevel::Warn => warn(line),
        CheckLevel::Error => fail(line),
    }
    if c.level != CheckLevel::Ok
        && let Some(h) = &c.hint
    {
        hint(h);
    }
}

pub fn mk(level: CheckLevel, name: &str, detail: impl Into<String>, hint: Option<String>) -> Check {
    Check {
        name: name.to_string(),
        level,
        detail: detail.into(),
        hint,
    }
}

pub fn ck_ok(name: &str, detail: impl Into<String>) -> Check {
    mk(CheckLevel::Ok, name, detail, None)
}

pub fn ck_warn(name: &str, detail: impl Into<String>, hint: impl Into<String>) -> Check {
    mk(CheckLevel::Warn, name, detail, Some(hint.into()))
}

pub fn ck_err(name: &str, detail: impl Into<String>, hint: impl Into<String>) -> Check {
    mk(CheckLevel::Error, name, detail, Some(hint.into()))
}

/// Imprime `value` como JSON con formato.
pub fn print_json(value: &impl serde::Serialize) -> anyhow::Result<()> {
    println!("{}", serde_json::to_string_pretty(value)?);
    Ok(())
}

/// Indicador de actividad (solo en terminal). Llamar a `finish_and_clear` al terminar.
pub fn spinner(msg: &str) -> indicatif::ProgressBar {
    if !std::io::stderr().is_terminal() {
        return indicatif::ProgressBar::hidden();
    }
    let pb = indicatif::ProgressBar::new_spinner();
    pb.set_message(msg.to_string());
    pb.enable_steady_tick(std::time::Duration::from_millis(100));
    pb
}
