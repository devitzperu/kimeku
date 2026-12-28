//! `kimeku apikey`: crear, listar y revocar API keys.

use anyhow::bail;
use kimeku_authz::Scope;
use kimeku_server::activity::{self, Entry};
use serde::Serialize;
use sqlx::PgPool;

use super::{Ctx, single_org, ui, validate_email};
use crate::cli::ApiKeyCommand;

pub async fn run(ctx: &Ctx, cmd: ApiKeyCommand) -> anyhow::Result<()> {
    match cmd {
        ApiKeyCommand::Create {
            user,
            service,
            name,
            scopes,
            expires,
        } => create(ctx, user, service, name, scopes, expires).await,
        ApiKeyCommand::List { user } => list(ctx, user).await,
        ApiKeyCommand::Revoke { prefix } => revoke(ctx, &prefix).await,
    }
}

/// `30d` / `12h` → horas. Máximo 10 años.
pub fn parse_expires(s: &str) -> anyhow::Result<i64> {
    let s = s.trim();
    let (num, unit) = s.split_at(s.len().saturating_sub(1));
    let n: i64 =
        num.parse().ok().filter(|n| *n > 0).ok_or_else(|| {
            anyhow::anyhow!("caducidad inválida '{s}': usa por ejemplo 30d o 12h")
        })?;
    let hours = match unit {
        "d" => n.checked_mul(24),
        "h" => Some(n),
        _ => None,
    }
    .ok_or_else(|| anyhow::anyhow!("caducidad inválida '{s}': usa por ejemplo 30d o 12h"))?;
    if hours > 24 * 3650 {
        bail!("caducidad demasiado larga (máximo 3650d)");
    }
    Ok(hours)
}

/// Valida y normaliza scopes (sin repetidos, en el orden dado).
pub fn parse_scopes(raw: &[String]) -> anyhow::Result<Vec<Scope>> {
    let mut out: Vec<Scope> = Vec::new();
    for s in raw.iter().map(|s| s.trim()).filter(|s| !s.is_empty()) {
        let sc = Scope::parse(s).ok_or_else(|| {
            anyhow::anyhow!(
                "scope desconocido '{s}'. Válidos: {}",
                Scope::ALL
                    .iter()
                    .map(|s| s.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })?;
        if !out.contains(&sc) {
            out.push(sc);
        }
    }
    if out.is_empty() {
        bail!("indica al menos un scope con --scopes");
    }
    Ok(out)
}

fn service_slug(name: &str) -> anyhow::Result<String> {
    let n = name.trim().to_lowercase();
    if n.is_empty()
        || n.len() > 60
        || !n
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
    {
        bail!(
            "nombre de servicio inválido '{name}': usa minúsculas, números, '-' o '_' (máximo 60)"
        );
    }
    Ok(n)
}

/// Busca o crea la cuenta de servicio. Devuelve `(id, role)`.
async fn service_account(
    tx: &mut sqlx::PgConnection,
    org_id: &str,
    name: &str,
    wants_admin: bool,
) -> anyhow::Result<(String, String)> {
    let slug = service_slug(name)?;
    let email = format!("{slug}@service.kimeku.invalid");
    let existing: Option<(String, String, bool, bool)> = sqlx::query_as(
        "SELECT id, role, is_service, disabled_at IS NOT NULL FROM users WHERE org_id = $1 AND email = $2",
    )
    .bind(org_id)
    .bind(&email)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((id, role, is_service, disabled)) = existing {
        if !is_service {
            bail!("{email} existe pero no es una cuenta de servicio");
        }
        if disabled {
            bail!("la cuenta de servicio {slug} está deshabilitada");
        }
        if wants_admin && role != "ADMIN" {
            bail!(
                "la cuenta de servicio {slug} tiene rol {role}: el scope admin requiere ADMIN \
                 (kimeku user set-role {email} ADMIN)"
            );
        }
        ui::info(format!(
            "se usa la cuenta de servicio existente {slug} ({role})"
        ));
        return Ok((id, role));
    }
    let role = if wants_admin { "ADMIN" } else { "EDITOR" };
    let id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, password_hash, role, is_service)
         VALUES ($1, $2, $3, NULL, $4, true) RETURNING id",
    )
    .bind(org_id)
    .bind(format!("Servicio {slug}"))
    .bind(&email)
    .bind(role)
    .fetch_one(&mut *tx)
    .await?;
    activity::record_system(
        &mut *tx,
        org_id,
        Entry {
            entity_type: "user",
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(serde_json::json!({ "email": email, "role": role, "isService": true })),
            reason: Some("kimeku apikey create --service"),
        },
    )
    .await?;
    ui::ok(format!(
        "cuenta de servicio {slug} creada (rol {role}, sin contraseña)"
    ));
    Ok((id, role.to_string()))
}

async fn create(
    ctx: &Ctx,
    user: Option<String>,
    service: Option<String>,
    name: String,
    scopes: Vec<String>,
    expires: Option<String>,
) -> anyhow::Result<()> {
    let name = name.trim().to_string();
    if name.is_empty() || name.chars().count() > 100 {
        bail!("--name debe tener entre 1 y 100 caracteres");
    }
    let scopes = parse_scopes(&scopes)?;
    let wants_admin = scopes.contains(&Scope::Admin);
    let expires_hours = expires.as_deref().map(parse_expires).transpose()?;

    let (_cfg, pool) = ctx.config_and_pool().await?;
    let (org_id, _) = single_org(&pool).await?;
    let mut tx = pool.begin().await?;

    let (user_id, owner_label) = match (user, service) {
        (Some(email), None) => {
            let email = validate_email(&email)?;
            let row: Option<(String, String, bool, bool)> = sqlx::query_as(
                "SELECT id, role, is_service, disabled_at IS NOT NULL FROM users WHERE org_id = $1 AND email = $2",
            )
            .bind(&org_id)
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await?;
            let Some((id, role, _svc, disabled)) = row else {
                bail!("no existe el usuario {email}");
            };
            if disabled {
                bail!("el usuario {email} está deshabilitado");
            }
            if role == "CLIENT" {
                bail!("los usuarios CLIENT no pueden usar la API");
            }
            if wants_admin && role != "ADMIN" {
                bail!("el scope admin requiere un usuario ADMIN ({email} es {role})");
            }
            (id, email)
        }
        (None, Some(svc)) => {
            let (id, _) = service_account(&mut tx, &org_id, &svc, wants_admin).await?;
            (id, format!("servicio {svc}"))
        }
        _ => bail!("indica --user <email> o --service <nombre>"),
    };

    let key = kimeku_server::auth::api_key::generate();
    let scope_strs: Vec<String> = scopes.iter().map(|s| s.as_str().to_string()).collect();
    let (id, expires_at): (String, Option<String>) = sqlx::query_as(
        "INSERT INTO api_keys (org_id, user_id, name, prefix, hash_algo, key_hash, scopes, expires_at)
         VALUES ($1, $2, $3, $4, 'sha256', $5, $6,
                 CASE WHEN $7::int IS NULL THEN NULL ELSE now() + make_interval(hours => $7::int) END)
         RETURNING id, to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"')",
    )
    .bind(&org_id)
    .bind(&user_id)
    .bind(&name)
    .bind(&key.prefix)
    .bind(&key.hash)
    .bind(&scope_strs)
    .bind(expires_hours.map(|h| h as i32))
    .fetch_one(&mut *tx)
    .await?;
    activity::record_system(
        &mut tx,
        &org_id,
        Entry {
            entity_type: "api_key",
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(serde_json::json!({
                "name": name, "prefix": key.prefix, "userId": user_id, "scopes": scope_strs,
            })),
            reason: Some("kimeku apikey create"),
        },
    )
    .await?;
    tx.commit().await?;
    pool.close().await;

    if ctx.json {
        return ui::print_json(&serde_json::json!({
            "id": id,
            "prefix": key.prefix,
            "key": key.plaintext,
            "scopes": scope_strs,
            "expiresAt": expires_at,
        }));
    }
    ui::ok(format!(
        "API key '{name}' creada para {owner_label} (scopes: {})",
        scope_strs.join(",")
    ));
    if let Some(t) = expires_at {
        ui::info(format!("caduca: {t}"));
    }
    println!();
    println!("  {}", key.plaintext);
    println!();
    ui::warn(
        "Guárdala ahora en un lugar seguro: NO se volverá a mostrar (en la base solo queda su hash).",
    );
    ui::info("Uso: cabecera  X-API-Key: <clave>");
    Ok(())
}

/// Fecha UTC en RFC 3339 (sin depender de tipos de fecha en sqlx).
const TS: &str = "YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"";

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct KeyRow {
    prefix: String,
    name: String,
    email: String,
    is_service: bool,
    scopes: Vec<String>,
    state: String,
    created_at: String,
    last_used_at: Option<String>,
    expires_at: Option<String>,
    revoked_at: Option<String>,
}

async fn list(ctx: &Ctx, user: Option<String>) -> anyhow::Result<()> {
    let (_cfg, pool) = ctx.config_and_pool().await?;
    let email = user.as_deref().map(validate_email).transpose()?;
    let sql = format!(
        "SELECT k.prefix, k.name, u.email::text AS email, u.is_service, k.scopes,
                CASE WHEN k.revoked_at IS NOT NULL THEN 'revocada'
                     WHEN k.expires_at IS NOT NULL AND k.expires_at <= now() THEN 'caducada'
                     ELSE 'activa' END AS state,
                to_char(k.created_at AT TIME ZONE 'UTC', '{TS}') AS created_at,
                to_char(k.last_used_at AT TIME ZONE 'UTC', '{TS}') AS last_used_at,
                to_char(k.expires_at AT TIME ZONE 'UTC', '{TS}') AS expires_at,
                to_char(k.revoked_at AT TIME ZONE 'UTC', '{TS}') AS revoked_at
         FROM api_keys k JOIN users u ON u.id = k.user_id
         WHERE ($1::text IS NULL OR u.email = $1::citext)
         ORDER BY k.created_at DESC"
    );
    // TS es una constante: no hay datos del usuario en el SQL.
    let rows: Vec<KeyRow> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(&email)
        .fetch_all(&pool)
        .await?;
    pool.close().await;
    if ctx.json {
        return ui::print_json(&rows);
    }
    if rows.is_empty() {
        ui::info("no hay API keys");
        return Ok(());
    }
    for r in &rows {
        println!(
            "  {}  {:<9} {:<24} {}{}  [{}]  creada {}  último uso {}{}",
            r.prefix,
            r.state,
            r.name,
            r.email,
            if r.is_service { " (servicio)" } else { "" },
            r.scopes.join(","),
            r.created_at,
            r.last_used_at.as_deref().unwrap_or("nunca"),
            r.expires_at
                .as_deref()
                .map(|e| format!("  caduca {e}"))
                .unwrap_or_default(),
        );
    }
    Ok(())
}

async fn revoke(ctx: &Ctx, prefix: &str) -> anyhow::Result<()> {
    let prefix = prefix.trim();
    if !prefix.starts_with("kmk_") && !prefix.starts_with("dia_") {
        bail!("prefijo inválido: debe empezar con kmk_ (ver kimeku apikey list)");
    }
    let (_cfg, pool) = ctx.config_and_pool().await?;
    let r = revoke_in(&pool, prefix).await;
    pool.close().await;
    r
}

async fn revoke_in(pool: &PgPool, prefix: &str) -> anyhow::Result<()> {
    let mut tx = pool.begin().await?;
    let row: Option<(String, String, String)> = sqlx::query_as(
        "UPDATE api_keys SET revoked_at = now() WHERE prefix = $1 AND revoked_at IS NULL
         RETURNING id, org_id, name",
    )
    .bind(prefix)
    .fetch_optional(&mut *tx)
    .await?;
    let Some((id, org_id, name)) = row else {
        bail!("no hay una API key activa con el prefijo {prefix}");
    };
    activity::record_system(
        &mut tx,
        &org_id,
        Entry {
            entity_type: "api_key",
            entity_id: &id,
            action: "revoked",
            before: None,
            after: Some(serde_json::json!({ "prefix": prefix, "name": name })),
            reason: Some("kimeku apikey revoke"),
        },
    )
    .await?;
    tx.commit().await?;
    ui::ok(format!("API key {prefix} ('{name}') revocada"));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expires_parsing() {
        assert_eq!(parse_expires("30d").unwrap(), 720);
        assert_eq!(parse_expires("12h").unwrap(), 12);
        for bad in ["", "d", "0d", "-1d", "10m", "abc", "99999d"] {
            assert!(parse_expires(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn scopes_parsing() {
        let s = parse_scopes(&[
            "read:processes".into(),
            " write:bitacora".into(),
            "read:processes".into(),
        ])
        .unwrap();
        assert_eq!(s, vec![Scope::ReadProcesses, Scope::WriteBitacora]);
        assert!(parse_scopes(&["read:todo".into()]).is_err());
        assert!(parse_scopes(&[]).is_err());
    }

    #[test]
    fn service_names() {
        assert_eq!(service_slug("ERP-1").unwrap(), "erp-1");
        assert!(service_slug("con espacio").is_err());
        assert!(service_slug("").is_err());
    }
}
