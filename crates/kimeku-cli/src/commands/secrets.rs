//! `kimeku secrets`: generar, listar, rotar y recifrar.

use anyhow::{Context, bail};
use kimeku_core::config::parse_keyring;
use kimeku_core::crypto::{EncryptionKey, Keyring, SecretFormat, generate_secret};
use kimeku_core::secrets_file::{self, MAX_SESSION_KEYS, SecretsFile, mask};
use serde::Serialize;

use super::{Ctx, env_set, pg, service, ui};
use crate::cli::{SecretFormatArg, SecretName, SecretsCommand};

pub fn generate(length: usize, format: SecretFormatArg) -> anyhow::Result<()> {
    if !(32..=1024).contains(&length) {
        bail!("la longitud debe estar entre 32 y 1024 caracteres");
    }
    let fmt = match format {
        SecretFormatArg::Hex => SecretFormat::Hex,
        SecretFormatArg::Base64url => SecretFormat::Base64Url,
    };
    println!("{}", generate_secret(length, fmt));
    Ok(())
}

pub async fn run(ctx: &Ctx, cmd: SecretsCommand) -> anyhow::Result<()> {
    match cmd {
        SecretsCommand::Generate { length, format } => generate(length, format),
        SecretsCommand::List => list(ctx),
        SecretsCommand::Rotate {
            name,
            all,
            force,
            restart,
        } => {
            let names = if all {
                vec![
                    SecretName::Session,
                    SecretName::Encryption,
                    SecretName::Database,
                ]
            } else {
                name.into_iter().collect()
            };
            rotate(ctx, &names, force).await?;
            maybe_restart(restart)
        }
        SecretsCommand::Reencrypt { restart } => {
            reencrypt(ctx).await?;
            maybe_restart(restart)
        }
    }
}

fn maybe_restart(restart: bool) -> anyhow::Result<()> {
    if restart {
        service::restart_if_installed()
    } else {
        ui::info(
            "Los cambios se aplican al reiniciar el servidor (sudo systemctl restart kimeku, o usa --restart)",
        );
        Ok(())
    }
}

/// Secretos conocidos: (variable, descripción).
const KNOWN: &[(&str, &str)] = &[
    ("KIMEKU_SESSION_KEYS", "llavero de sesiones"),
    ("KIMEKU_ENCRYPTION_KEYS", "llavero de cifrado"),
    ("KIMEKU_LEGACY_ENCRYPTION_KEY", "clave de cifrado de la v0"),
    ("KIMEKU_DB_PASSWORD", "contraseña de PostgreSQL"),
    ("KIMEKU_DATABASE_URL", "URL de PostgreSQL"),
    ("KIMEKU_VAPID_PUBLIC_KEY", "VAPID pública"),
    ("KIMEKU_VAPID_PRIVATE_KEY", "VAPID privada"),
    ("KIMEKU_VAPID_SUBJECT", "VAPID contacto"),
    ("KIMEKU_GITHUB_CLIENT_SECRET", "OAuth GitHub"),
    ("KIMEKU_GITLAB_CLIENT_SECRET", "OAuth GitLab"),
];

#[derive(Serialize)]
struct SecretInfo {
    name: &'static str,
    description: &'static str,
    source: &'static str,
    /// Para llaveros: kids en orden (el primero es el activo).
    #[serde(skip_serializing_if = "Option::is_none")]
    kids: Option<Vec<String>>,
    masked: String,
}

fn list(ctx: &Ctx) -> anyhow::Result<()> {
    let file = SecretsFile::load(&ctx.secrets_path())?;
    let mut out = Vec::new();
    for (name, description) in KNOWN {
        let (value, source) = match std::env::var(name).ok().filter(|v| !v.is_empty()) {
            Some(v) => (v, "entorno"),
            None => match file.get(name).filter(|v| !v.is_empty()) {
                Some(v) => (v, "secrets.env"),
                None => continue,
            },
        };
        let is_ring = name.ends_with("_KEYS");
        let kids = is_ring.then(|| {
            parse_keyring(&value)
                .map(|r| r.into_iter().map(|(k, _)| k).collect())
                .unwrap_or_default()
        });
        let masked = if *name == "KIMEKU_DATABASE_URL" {
            pg::redact_url(&value)
        } else if is_ring {
            // Solo los kids: nada del valor.
            "••••".into()
        } else if name.ends_with("PUBLIC_KEY") || name.ends_with("SUBJECT") {
            value.clone()
        } else {
            mask(&value)
        };
        out.push(SecretInfo {
            name,
            description,
            source,
            kids,
            masked,
        });
    }
    if ctx.json {
        return ui::print_json(&out);
    }
    ui::title(&format!("Secretos ({})", ctx.secrets_path().display()));
    for s in &out {
        let kids = s
            .kids
            .as_ref()
            .map(|k| {
                format!(
                    "  claves: {} (activa {})",
                    k.join(","),
                    k.first().map(String::as_str).unwrap_or("?")
                )
            })
            .unwrap_or_default();
        println!("  {:<30} {:<12} {}{}", s.name, s.source, s.masked, kids);
    }
    if out.is_empty() {
        ui::warn("no hay secretos configurados: ejecuta kimeku setup");
    }
    Ok(())
}

/// Falla si la variable viene del entorno (gana sobre secrets.env: cambiar el archivo no serviría).
fn refuse_env(key: &str) -> anyhow::Result<()> {
    if env_set(key) {
        bail!(
            "{key} está definida en el entorno y tiene prioridad sobre secrets.env: rótala donde se define \
             (p. ej. el gestor de secretos) o quítala del entorno"
        );
    }
    Ok(())
}

async fn rotate(ctx: &Ctx, names: &[SecretName], force: bool) -> anyhow::Result<()> {
    if force && names.contains(&SecretName::Encryption) && names.len() == 1 {
        bail!(
            "--force no aplica a encryption (dejaría datos ilegibles). Rota y luego ejecuta: kimeku secrets reencrypt"
        );
    }
    let path = ctx.secrets_path();
    let cfg = ctx.load_config()?;
    let mut file = SecretsFile::load(&path)?;
    let mut messages = Vec::new();
    let mut db_password: Option<zeroize::Zeroizing<String>> = None;

    for name in names {
        match name {
            SecretName::Session => {
                refuse_env("KIMEKU_SESSION_KEYS")?;
                let secret = generate_secret(128, SecretFormat::Hex);
                let (ring, kid) = secrets_file::rotate_keyring(
                    file.get("KIMEKU_SESSION_KEYS").as_deref(),
                    "s",
                    &secret,
                    Some(MAX_SESSION_KEYS),
                    force,
                )?;
                file.set("KIMEKU_SESSION_KEYS", &ring)?;
                messages.push(if force {
                    format!("sesiones: nueva clave {kid}; las anteriores se eliminaron (se cerrarán todas las sesiones)")
                } else {
                    format!(
                        "sesiones: nueva clave {kid} activa; las anteriores siguen verificando (máximo {MAX_SESSION_KEYS})"
                    )
                });
            }
            SecretName::Encryption => {
                refuse_env("KIMEKU_ENCRYPTION_KEYS")?;
                let secret = EncryptionKey::generate_b64();
                let (ring, kid) = secrets_file::rotate_keyring(
                    file.get("KIMEKU_ENCRYPTION_KEYS").as_deref(),
                    "e",
                    &secret,
                    None,
                    false,
                )?;
                file.set("KIMEKU_ENCRYPTION_KEYS", &ring)?;
                messages.push(format!(
                    "cifrado: nueva clave {kid} activa; las anteriores siguen descifrando hasta `kimeku secrets reencrypt`"
                ));
            }
            SecretName::Database => {
                refuse_env("KIMEKU_DB_PASSWORD")?;
                refuse_env("KIMEKU_DATABASE_URL")?;
                let url_in_file = file.contains("KIMEKU_DATABASE_URL");
                if cfg
                    .database_url
                    .as_deref()
                    .is_some_and(|u| !u.trim().is_empty())
                    && !url_in_file
                {
                    bail!(
                        "database_url está en kimeku.toml: muévela a secrets.env (KIMEKU_DATABASE_URL) \
                         o usa db_host/db_user/db_name para poder rotar la contraseña"
                    );
                }
                let pw = pg::new_db_password();
                if let Some(raw) = file.get("KIMEKU_DATABASE_URL").filter(|s| !s.is_empty()) {
                    let mut u = url::Url::parse(&raw).context("KIMEKU_DATABASE_URL inválida")?;
                    u.set_password(Some(&pw))
                        .map_err(|_| anyhow::anyhow!("no se pudo poner la contraseña en la URL"))?;
                    file.set("KIMEKU_DATABASE_URL", u.as_str())?;
                } else {
                    file.set("KIMEKU_DB_PASSWORD", &pw)?;
                }
                db_password = Some(pw);
                messages.push(
                    "base de datos: contraseña nueva aplicada (ALTER ROLE) y guardada".into(),
                );
            }
        }
    }

    // Copia de seguridad antes de escribir.
    let previous = SecretsFile::load(&path)?;
    if let Some(b) = secrets_file::backup(&path)? {
        ui::info(format!("copia de seguridad: {}", b.display()));
    }

    if let Some(pw) = db_password {
        // Conectar con la contraseña ACTUAL, escribir el archivo nuevo y cambiar la contraseña.
        // Si ALTER ROLE falla se restaura el archivo anterior.
        let pool = ctx.connect(&cfg).await?;
        let user: String = sqlx::query_scalar("SELECT current_user::text")
            .fetch_one(&pool)
            .await?;
        pg::validate_identifier("usuario de base de datos", &user)?;
        file.write_atomic(&path)?;
        let sql = format!(
            "ALTER ROLE {} WITH PASSWORD {}",
            pg::quote_ident(&user),
            pg::password_literal(&pw)?
        );
        if let Err(e) = sqlx::query(sqlx::AssertSqlSafe(sql)).execute(&pool).await {
            previous.write_atomic(&path)?;
            pool.close().await;
            return Err(anyhow::Error::from(e).context("ALTER ROLE falló; secrets.env sin cambios"));
        }
        pool.close().await;
        // Comprobar que la nueva contraseña funciona.
        let cfg2 = ctx.load_config()?;
        let check = ctx.connect(&cfg2).await;
        match check {
            Ok(p) => p.close().await,
            Err(e) => {
                ui::fail(format!("la nueva contraseña no permite conectar: {e:#}"));
                ui::hint(
                    "Revisa pg_hba.conf; la copia de seguridad tiene la contraseña anterior (ya no válida en el servidor)",
                );
            }
        }
        ui::warn(
            "el servidor en marcha abrirá nuevas conexiones con la contraseña anterior hasta reiniciarlo",
        );
    } else {
        file.write_atomic(&path)?;
    }

    // Validar el resultado
    let cfg = ctx.load_config()?;
    cfg.session_keyring()?;
    cfg.keyring()?;
    for m in messages {
        ui::ok(m);
    }
    Ok(())
}

/// Recifra un valor si hace falta. `None` si ya usa la clave activa.
fn reencrypt_value(ring: &Keyring, value: &str) -> anyhow::Result<Option<String>> {
    if value.is_empty() {
        return Ok(None);
    }
    if Keyring::is_encrypted(value) {
        if !ring.needs_reencrypt(value) {
            return Ok(None);
        }
        let plain = ring.decrypt(value)?;
        Ok(Some(ring.encrypt(&plain)?))
    } else {
        // Valor en claro (datos antiguos): se cifra.
        Ok(Some(ring.encrypt(value)?))
    }
}

async fn reencrypt(ctx: &Ctx) -> anyhow::Result<()> {
    let path = ctx.secrets_path();
    let cfg = ctx.load_config()?;
    let ring = cfg.keyring()?;
    let active = ring.active_kid().unwrap_or("?").to_string();
    let pool = ctx.connect(&cfg).await?;
    if kimeku_core::db::pending_migrations(&pool).await? > 0 {
        bail!("hay migraciones pendientes: ejecuta kimeku db migrate primero");
    }

    let mut tx = pool.begin().await?;
    let mut changed = 0usize;
    let mut total = 0usize;

    let rows: Vec<(String, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT id, access_token_enc, refresh_token_enc FROM oauth_accounts
         WHERE access_token_enc IS NOT NULL OR refresh_token_enc IS NOT NULL FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (id, access, refresh) in rows {
        let mut new_access = None;
        let mut new_refresh = None;
        if let Some(v) = &access {
            total += 1;
            new_access = reencrypt_value(&ring, v)
                .with_context(|| format!("oauth_accounts {id}: access_token_enc"))?;
        }
        if let Some(v) = &refresh {
            total += 1;
            new_refresh = reencrypt_value(&ring, v)
                .with_context(|| format!("oauth_accounts {id}: refresh_token_enc"))?;
        }
        if new_access.is_some() || new_refresh.is_some() {
            changed += new_access.is_some() as usize + new_refresh.is_some() as usize;
            sqlx::query(
                "UPDATE oauth_accounts SET access_token_enc = COALESCE($2, access_token_enc),
                        refresh_token_enc = COALESCE($3, refresh_token_enc) WHERE id = $1",
            )
            .bind(&id)
            .bind(new_access)
            .bind(new_refresh)
            .execute(&mut *tx)
            .await?;
        }
    }

    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT id, webhook_secret_enc FROM repo_bindings WHERE webhook_secret_enc IS NOT NULL FOR UPDATE",
    )
    .fetch_all(&mut *tx)
    .await?;
    for (id, v) in rows {
        total += 1;
        if let Some(new) = reencrypt_value(&ring, &v)
            .with_context(|| format!("repo_bindings {id}: webhook_secret_enc"))?
        {
            changed += 1;
            sqlx::query("UPDATE repo_bindings SET webhook_secret_enc = $2 WHERE id = $1")
                .bind(&id)
                .bind(new)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    pool.close().await;
    ui::ok(format!(
        "{changed} de {total} valor(es) recifrado(s) con la clave {active}"
    ));

    // Retirar claves viejas de secrets.env
    if env_set("KIMEKU_ENCRYPTION_KEYS") {
        ui::warn(
            "KIMEKU_ENCRYPTION_KEYS viene del entorno: quita las claves anteriores donde se define",
        );
        return Ok(());
    }
    let mut file = SecretsFile::load(&path)?;
    let mut removed_any = false;
    let mut removed_names = Vec::new();
    if let Some(raw) = file.get("KIMEKU_ENCRYPTION_KEYS") {
        let (only, removed) = secrets_file::keep_only_active(&raw)?;
        if !removed.is_empty() {
            file.set("KIMEKU_ENCRYPTION_KEYS", &only)?;
            removed_any = true;
            removed_names.extend(removed);
        }
    }
    if file.contains("KIMEKU_LEGACY_ENCRYPTION_KEY") && !env_set("KIMEKU_LEGACY_ENCRYPTION_KEY") {
        file.remove("KIMEKU_LEGACY_ENCRYPTION_KEY");
        removed_any = true;
        removed_names.push("v1 (legado)".into());
    }
    if removed_any {
        if let Some(b) = secrets_file::backup(&path)? {
            ui::info(format!("copia de seguridad: {}", b.display()));
        }
        file.write_atomic(&path)?;
        ui::ok(format!(
            "claves anteriores retiradas de secrets.env: {}",
            removed_names.join(", ")
        ));
    } else {
        ui::ok("no había claves anteriores que retirar");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reencrypt_value_rules() {
        let k1 = EncryptionKey::new("e1", &EncryptionKey::generate_b64()).unwrap();
        let k2 = EncryptionKey::new("e2", &EncryptionKey::generate_b64()).unwrap();
        let old = Keyring::new(vec![k1.clone()]);
        let v = old.encrypt("tok").unwrap();
        let ring = Keyring::new(vec![k2, k1]);
        let re = reencrypt_value(&ring, &v).unwrap().unwrap();
        assert!(re.starts_with("enc:v2:e2:"));
        assert_eq!(&*ring.decrypt(&re).unwrap(), "tok");
        assert!(reencrypt_value(&ring, &re).unwrap().is_none());
        let plain = reencrypt_value(&ring, "en-claro").unwrap().unwrap();
        assert_eq!(&*ring.decrypt(&plain).unwrap(), "en-claro");
        assert!(reencrypt_value(&ring, "").unwrap().is_none());
        // clave desconocida: error (no se pierde el dato)
        let k3 = EncryptionKey::new("e3", &EncryptionKey::generate_b64()).unwrap();
        let other = Keyring::new(vec![k3]);
        assert!(reencrypt_value(&other, &v).is_err());
    }
}
