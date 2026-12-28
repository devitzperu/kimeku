//! `kimeku config`: configuración efectiva con los secretos ocultos.

use kimeku_core::secrets_file::mask;
use serde_json::Value;

use super::{Ctx, ui};

/// Campos que contienen secretos.
pub const SECRET_FIELDS: &[&str] = &[
    "db_password",
    "session_keys",
    "encryption_keys",
    "legacy_encryption_key",
    "vapid_private_key",
    "github_client_secret",
    "gitlab_client_secret",
];

/// Configuración como JSON con los secretos enmascarados (`••••<últimos 4>`).
pub fn masked(cfg: &kimeku_core::Config) -> anyhow::Result<serde_json::Map<String, Value>> {
    let Value::Object(mut map) = serde_json::to_value(cfg)? else {
        anyhow::bail!("configuración inesperada");
    };
    for f in SECRET_FIELDS {
        if let Some(Value::String(s)) = map.get(*f) {
            let m = if f.ends_with("_keys") {
                // Llaveros: solo los identificadores de clave, nada del valor.
                match kimeku_core::config::parse_keyring(s) {
                    Ok(r) => format!(
                        "•••• (claves: {})",
                        r.iter()
                            .map(|(k, _)| k.as_str())
                            .collect::<Vec<_>>()
                            .join(",")
                    ),
                    Err(_) => "•••• (formato inválido)".into(),
                }
            } else {
                mask(s)
            };
            map.insert((*f).to_string(), Value::String(m));
        }
    }
    if let Some(Value::String(_)) = map.get("database_url") {
        map.insert(
            "database_url".into(),
            Value::String(super::pg::db_display(cfg)),
        );
    }
    map.insert(
        "effective_database_url".into(),
        Value::String(super::pg::db_display(cfg)),
    );
    Ok(map)
}

pub fn run(ctx: &Ctx) -> anyhow::Result<()> {
    let cfg = ctx.load_config()?;
    let map = masked(&cfg)?;
    if ctx.json {
        return ui::print_json(&map);
    }
    ui::title(&format!("Configuración efectiva ({})", ctx.dir.display()));
    println!("  (prioridad: valores por defecto < kimeku.toml < secrets.env < variables KIMEKU_*)");
    println!();
    let width = map.keys().map(|k| k.len()).max().unwrap_or(0);
    for (k, v) in &map {
        let shown = match v {
            Value::Null => "—".to_string(),
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        println!("  {k:width$}  {shown}");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_masked() {
        let cfg = kimeku_core::Config {
            db_password: Some("0123456789abcdefXYZW".into()),
            session_keys: Some(format!("s1:{}", "a".repeat(128))),
            database_url: Some("postgresql://u:secreta123456@h/db".into()),
            ..Default::default()
        };
        let m = masked(&cfg).unwrap();
        let text = serde_json::to_string(&m).unwrap();
        assert!(!text.contains("0123456789abcdef"));
        assert!(!text.contains("secreta123456"));
        assert!(!text.contains(&"a".repeat(20)));
        assert_eq!(m["db_password"], "••••XYZW");
    }
}
