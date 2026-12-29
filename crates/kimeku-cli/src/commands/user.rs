//! `kimeku user`: crear, restablecer contraseña, cambiar rol y listar.

use anyhow::bail;
use kimeku_server::activity::{self, Entry};
use serde::Serialize;

use super::{Ctx, read_new_password, single_org, ui, validate_email};
use crate::cli::UserCommand;

pub async fn run(ctx: &Ctx, cmd: UserCommand) -> anyhow::Result<()> {
    match cmd {
        UserCommand::Create {
            email,
            name,
            role,
            password_stdin,
        } => create(ctx, &email, &name, &role, password_stdin).await,
        UserCommand::ResetPassword {
            email,
            password_stdin,
        } => reset_password(ctx, &email, password_stdin).await,
        UserCommand::SetRole { email, role } => set_role(ctx, &email, &role).await,
        UserCommand::List => list(ctx).await,
    }
}

/// Roles que se pueden asignar desde el CLI (CLIENT necesita un cliente: se gestiona en la web).
pub fn parse_internal_role(role: &str) -> anyhow::Result<&'static str> {
    match role.trim().to_ascii_uppercase().as_str() {
        "ADMIN" => Ok("ADMIN"),
        "EDITOR" => Ok("EDITOR"),
        "VIEWER" => Ok("VIEWER"),
        "CLIENT" => bail!("el rol CLIENT requiere un cliente: invítalo desde la aplicación web"),
        other => bail!("rol inválido '{other}': usa ADMIN, EDITOR o VIEWER"),
    }
}

async fn create(
    ctx: &Ctx,
    email: &str,
    name: &str,
    role: &str,
    password_stdin: bool,
) -> anyhow::Result<()> {
    let email = validate_email(email)?;
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 200 {
        bail!("--name debe tener entre 1 y 200 caracteres");
    }
    let role = parse_internal_role(role)?;
    let (_cfg, pool) = ctx.config_and_pool().await?;
    let (org_id, _) = single_org(&pool).await?;
    let taken: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE org_id = $1 AND email = $2)")
            .bind(&org_id)
            .bind(&email)
            .fetch_one(&pool)
            .await?;
    if taken {
        bail!("ya existe un usuario con el email {email}");
    }
    let pw = read_new_password(password_stdin, &format!("Contraseña para {email}"))?;
    let hash = kimeku_core::password::hash_password(&pw)?;
    let mut tx = pool.begin().await?;
    let id: String = sqlx::query_scalar(
        "INSERT INTO users (org_id, name, email, password_hash, role) VALUES ($1, $2, $3, $4, $5) RETURNING id",
    )
    .bind(&org_id)
    .bind(name)
    .bind(&email)
    .bind(&hash)
    .bind(role)
    .fetch_one(&mut *tx)
    .await?;
    activity::record_system(
        &mut tx,
        &org_id,
        Entry {
            entity_type: "user",
            entity_id: &id,
            action: "created",
            before: None,
            after: Some(serde_json::json!({ "email": email, "name": name, "role": role })),
            reason: Some("kimeku user create"),
        },
    )
    .await?;
    tx.commit().await?;
    pool.close().await;
    ui::ok(format!("usuario {email} creado con rol {role}"));
    Ok(())
}

async fn reset_password(ctx: &Ctx, email: &str, password_stdin: bool) -> anyhow::Result<()> {
    let email = validate_email(email)?;
    let (_cfg, pool) = ctx.config_and_pool().await?;
    let (org_id, _) = single_org(&pool).await?;
    let row: Option<(String, bool)> =
        sqlx::query_as("SELECT id, is_service FROM users WHERE org_id = $1 AND email = $2")
            .bind(&org_id)
            .bind(&email)
            .fetch_optional(&pool)
            .await?;
    let Some((id, is_service)) = row else {
        bail!("no existe el usuario {email}");
    };
    if is_service {
        bail!("{email} es una cuenta de servicio: no tiene contraseña (usa API keys)");
    }
    let pw = read_new_password(password_stdin, &format!("Nueva contraseña para {email}"))?;
    let hash = kimeku_core::password::hash_password(&pw)?;
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE users SET password_hash = $2 WHERE id = $1")
        .bind(&id)
        .bind(&hash)
        .execute(&mut *tx)
        .await?;
    let revoked = sqlx::query(
        "UPDATE sessions SET revoked_at = now() WHERE user_id = $1 AND revoked_at IS NULL",
    )
    .bind(&id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    activity::record_system(
        &mut tx,
        &org_id,
        Entry {
            entity_type: "user",
            entity_id: &id,
            action: "password_reset",
            before: None,
            after: Some(serde_json::json!({ "sessionsRevoked": revoked })),
            reason: Some("kimeku user reset-password"),
        },
    )
    .await?;
    tx.commit().await?;
    pool.close().await;
    ui::ok(format!(
        "contraseña de {email} restablecida; {revoked} sesión(es) cerrada(s)"
    ));
    Ok(())
}

async fn set_role(ctx: &Ctx, email: &str, role: &str) -> anyhow::Result<()> {
    let email = validate_email(email)?;
    let role = parse_internal_role(role)?;
    let (_cfg, pool) = ctx.config_and_pool().await?;
    let (org_id, _) = single_org(&pool).await?;
    let mut tx = pool.begin().await?;
    // Bloquear a los administradores para que dos cambios simultáneos no dejen la org sin ADMIN.
    let admins: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM users WHERE org_id = $1 AND role = 'ADMIN' AND disabled_at IS NULL
         AND NOT is_service FOR UPDATE",
    )
    .bind(&org_id)
    .fetch_all(&mut *tx)
    .await?;
    let row: Option<(String, String)> =
        sqlx::query_as("SELECT id, role FROM users WHERE org_id = $1 AND email = $2 FOR UPDATE")
            .bind(&org_id)
            .bind(&email)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((id, current)) = row else {
        bail!("no existe el usuario {email}");
    };
    if current == role {
        ui::ok(format!("{email} ya tiene el rol {role}"));
        return Ok(());
    }
    if current == "CLIENT" {
        bail!("{email} es CLIENT (asociado a un cliente): cámbialo desde la aplicación web");
    }
    if current == "ADMIN" && role != "ADMIN" && admins.len() <= 1 && admins.contains(&id) {
        bail!("{email} es el último ADMIN: crea o promueve otro administrador antes");
    }
    sqlx::query("UPDATE users SET role = $2 WHERE id = $1")
        .bind(&id)
        .bind(role)
        .execute(&mut *tx)
        .await?;
    activity::record_system(
        &mut tx,
        &org_id,
        Entry {
            entity_type: "user",
            entity_id: &id,
            action: "role_changed",
            before: Some(serde_json::json!({ "role": current })),
            after: Some(serde_json::json!({ "role": role })),
            reason: Some("kimeku user set-role"),
        },
    )
    .await?;
    if current == "ADMIN" && role != "ADMIN" {
        // Quien deja de ser ADMIN ya no puede invitar: sus invitaciones pendientes caen.
        let dropped: Vec<(String, String, String)> = sqlx::query_as(
            "DELETE FROM invitations
             WHERE org_id = $1 AND invited_by = $2 AND accepted_at IS NULL
             RETURNING id, email::text, role",
        )
        .bind(&org_id)
        .bind(&id)
        .fetch_all(&mut *tx)
        .await?;
        for (inv_id, inv_email, inv_role) in &dropped {
            activity::record_system(
                &mut tx,
                &org_id,
                Entry {
                    entity_type: "invitation",
                    entity_id: inv_id,
                    action: "revoked",
                    before: Some(serde_json::json!({
                        "email": inv_email, "role": inv_role, "invitedBy": id,
                    })),
                    after: None,
                    reason: Some("inviter_demoted"),
                },
            )
            .await?;
        }
        if !dropped.is_empty() {
            ui::info(format!(
                "{} invitación(es) pendiente(s) de {email} revocada(s)",
                dropped.len()
            ));
        }
    }
    tx.commit().await?;
    pool.close().await;
    ui::ok(format!("{email}: {current} → {role}"));
    Ok(())
}

#[derive(Serialize, sqlx::FromRow)]
#[serde(rename_all = "camelCase")]
struct UserRow {
    email: String,
    name: String,
    role: String,
    is_service: bool,
    disabled: bool,
    last_login_at: Option<String>,
}

async fn list(ctx: &Ctx) -> anyhow::Result<()> {
    let (_cfg, pool) = ctx.config_and_pool().await?;
    let rows: Vec<UserRow> = sqlx::query_as(
        "SELECT email::text AS email, name, role, is_service, disabled_at IS NOT NULL AS disabled,
                to_char(last_login_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"') AS last_login_at
         FROM users ORDER BY role, email",
    )
    .fetch_all(&pool)
    .await?;
    pool.close().await;
    if ctx.json {
        return ui::print_json(&rows);
    }
    if rows.is_empty() {
        ui::info("no hay usuarios");
    }
    for r in &rows {
        println!(
            "  {:<7} {:<36} {}{}{}  último acceso {}",
            r.role,
            r.email,
            r.name,
            if r.is_service { " (servicio)" } else { "" },
            if r.disabled { " (deshabilitado)" } else { "" },
            r.last_login_at.as_deref().unwrap_or("nunca")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles() {
        assert_eq!(parse_internal_role("admin").unwrap(), "ADMIN");
        assert_eq!(parse_internal_role("VIEWER").unwrap(), "VIEWER");
        assert!(parse_internal_role("CLIENT").is_err());
        assert!(parse_internal_role("root").is_err());
    }
}
