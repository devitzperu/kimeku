//! Integraciones con GitHub y GitLab.
//!
//! - Vinculación de cuentas (OAuth + PKCE, solo acceso a repositorios; no es login):
//!   `GET /api/integrations`, `GET /api/integrations/{provider}/connect`,
//!   `GET /api/integrations/{provider}/callback`, `DELETE /api/integrations/{provider}`.
//! - Repositorio por proceso: `GET|PUT|DELETE /api/processes/{id}/repo-binding`,
//!   `POST .../webhook`, `POST .../sync`, `POST .../commit`.
//! - Webhooks entrantes (públicos, firmados): `POST /api/integrations/webhooks/{github,gitlab}`.
//!
//! Ver `domain::git` para el detalle de seguridad (estado OAuth, cifrado, validación).

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use kimeku_authz::{Action, Kind, Principal, ProcessInfo, Resource, can};
use serde::{Deserialize, Serialize};
use serde_json::json;
use utoipa::{IntoParams, ToSchema};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use std::net::IpAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use tokio::sync::Semaphore;

use crate::activity::{self, Entry};
use crate::auth::{Auth, ClientIp};
use crate::domain::flows::limiter::{SeenSet, WindowLimiter};
use crate::domain::flows::store::finish_tx;
use crate::domain::git::client::{FileWrite, GitClient};
use crate::domain::git::sync::{self as gsync, Actor, BINDING_COLUMNS, Binding, SyncOutcome};
use crate::domain::git::{
    self, Endpoints, GitError, ProviderKind, oauth, validate_branch, validate_repo_full_name,
    webhook,
};
use crate::{AppError, AppResult, AppState};
use kimeku_core::crypto::{SecretFormat, generate_secret};

const TAG: &str = "integraciones";

/// (provider, provider_account_id, scope, expires_at, updated_at)
type AccountRow = (String, String, Option<String>, Option<String>, String);
/// (id, path, last_sha, last_commit_sha)
type BlockShaRow = (String, Option<String>, Option<String>, Option<String>);
/// (path, cached_code, last_sha, last_commit_sha)
type CommitBlockRow = (Option<String>, String, Option<String>, Option<String>);

pub fn router() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(list_integrations))
        .routes(routes!(connect))
        .routes(routes!(callback))
        .routes(routes!(unlink))
        .routes(routes!(get_binding, put_binding, delete_binding))
        .routes(routes!(create_webhook))
        .routes(routes!(sync_binding))
        .routes(routes!(commit_block))
        .routes(routes!(webhook_github))
        .routes(routes!(webhook_gitlab))
}

// ───────────────────────── Utilidades ─────────────────────────

fn parse_provider(s: &str) -> AppResult<ProviderKind> {
    ProviderKind::parse(s).ok_or(AppError::NotFound)
}

fn endpoints(state: &AppState, kind: ProviderKind) -> AppResult<Endpoints> {
    Endpoints::from_config(&state.config, kind)
}

/// Solo sesiones de navegador (los flujos OAuth redirigen al navegador).
fn require_browser_session(p: &Principal) -> AppResult<()> {
    if p.api_key_id.is_some() {
        return Err(AppError::Forbidden);
    }
    Ok(())
}

/// Vincular/desvincular cuentas: el propio usuario, interno, con permiso de editar procesos.
fn authorize_link(p: &Principal) -> AppResult<()> {
    can(
        p,
        Action::Update,
        &Resource::User {
            org_id: p.org_id.clone(),
            user_id: p.user_id.clone(),
        },
    )?;
    can(
        p,
        Action::Create,
        &Resource::Kind {
            org_id: p.org_id.clone(),
            kind: Kind::Process,
        },
    )?;
    Ok(())
}

/// Carga la pertenencia del proceso (404 si no existe en la organización).
async fn process_info(state: &AppState, org_id: &str, id: &str) -> AppResult<ProcessInfo> {
    if id.is_empty() || id.len() > 64 {
        return Err(AppError::NotFound);
    }
    let created_by: Option<Option<String>> =
        sqlx::query_scalar("SELECT created_by FROM processes WHERE id = $1 AND org_id = $2")
            .bind(id)
            .bind(org_id)
            .fetch_optional(&state.pool)
            .await?;
    let Some(created_by) = created_by else {
        return Err(AppError::NotFound);
    };
    let area_ids: Vec<String> =
        sqlx::query_scalar("SELECT area_id FROM process_areas WHERE process_id = $1")
            .bind(id)
            .fetch_all(&state.pool)
            .await?;
    let client_ids: Vec<String> =
        sqlx::query_scalar("SELECT client_id FROM process_clients WHERE process_id = $1")
            .bind(id)
            .fetch_all(&state.pool)
            .await?;
    Ok(ProcessInfo {
        org_id: org_id.to_string(),
        created_by,
        area_ids,
        client_ids,
    })
}

/// Autoriza `action` sobre el proceso: invisible → 404; visible sin permiso → 403.
/// Los repositorios vinculados son información interna: `CLIENT` recibe 404.
async fn authorize_process(
    state: &AppState,
    p: &Principal,
    id: &str,
    action: Action,
) -> AppResult<()> {
    let info = process_info(state, &p.org_id, id).await?;
    let res = Resource::Process(info);
    if !p.role.is_internal() || can(p, Action::Read, &res).is_err() {
        return Err(AppError::NotFound);
    }
    can(p, action, &res)?;
    Ok(())
}

async fn binding_or_404(state: &AppState, org_id: &str, process_id: &str) -> AppResult<Binding> {
    let mut conn = state.pool.acquire().await?;
    gsync::load_binding(&mut conn, org_id, process_id)
        .await?
        .ok_or(AppError::NotFound)
}

// ───────────────────────── Cuentas vinculadas ─────────────────────────

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct IntegrationStatus {
    pub provider: ProviderKind,
    /// ¿El servidor tiene client id/secret para este proveedor?
    pub configured: bool,
    pub connected: bool,
    pub provider_account_id: Option<String>,
    pub scope: Option<String>,
    /// Expiración del token de acceso (RFC 3339), si expira.
    pub expires_at: Option<String>,
    pub connected_at: Option<String>,
}

const RFC3339: &str = "'YYYY-MM-DD\"T\"HH24:MI:SS\"Z\"'";

/// Proveedores y estado de vinculación del usuario actual (sin tokens).
#[utoipa::path(get, path = "/integrations", tag = TAG,
    responses((status = 200, body = Vec<IntegrationStatus>), (status = 401)))]
async fn list_integrations(
    State(state): State<AppState>,
    Auth(p): Auth,
) -> AppResult<Json<Vec<IntegrationStatus>>> {
    can(
        &p,
        Action::Read,
        &Resource::User {
            org_id: p.org_id.clone(),
            user_id: p.user_id.clone(),
        },
    )?;
    let rows: Vec<AccountRow> = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT provider, provider_account_id, scope,
                    to_char(expires_at AT TIME ZONE 'UTC', {RFC3339}),
                    to_char(updated_at AT TIME ZONE 'UTC', {RFC3339})
               FROM oauth_accounts
              WHERE user_id = $1 AND access_token_enc IS NOT NULL
              ORDER BY updated_at DESC"
    )))
    .bind(&p.user_id)
    .fetch_all(&state.pool)
    .await?;
    let mut out = Vec::new();
    for kind in ProviderKind::ALL {
        let configured = endpoints(&state, kind)
            .map(|e| e.is_configured())
            .unwrap_or(false);
        let row = rows.iter().find(|r| r.0 == kind.as_str());
        out.push(IntegrationStatus {
            provider: kind,
            configured,
            connected: row.is_some(),
            provider_account_id: row.map(|r| r.1.clone()),
            scope: row.and_then(|r| r.2.clone()),
            expires_at: row.and_then(|r| r.3.clone()),
            connected_at: row.map(|r| r.4.clone()),
        });
    }
    Ok(Json(out))
}

/// Inicia la vinculación: redirige al proveedor (state + PKCE S256).
#[utoipa::path(get, path = "/integrations/{provider}/connect", tag = TAG,
    params(("provider" = ProviderKind, Path, description = "github | gitlab")),
    responses((status = 303, description = "Redirección al proveedor"), (status = 400), (status = 401), (status = 403), (status = 404)))]
async fn connect(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(provider): Path<String>,
    jar: CookieJar,
) -> AppResult<(CookieJar, Redirect)> {
    let kind = parse_provider(&provider)?;
    require_browser_session(&p)?;
    authorize_link(&p)?;
    let ep = endpoints(&state, kind)?;
    let start = oauth::start(&state, &ep, &p.user_id)?;
    let cookie = Cookie::build((oauth::STATE_COOKIE, start.cookie_value))
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(state.config.is_https())
        .path(oauth::STATE_COOKIE_PATH)
        .max_age(cookie::time::Duration::seconds(oauth::STATE_TTL_SECS));
    Ok((jar.add(cookie), Redirect::to(start.url.as_str())))
}

#[derive(Deserialize, IntoParams)]
pub struct CallbackQuery {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
}

fn integrations_page(state: &AppState, query: &str) -> Redirect {
    Redirect::to(&format!(
        "{}/configuracion/integraciones?{query}",
        state.config.public_url.trim_end_matches('/')
    ))
}

/// Callback OAuth: valida state/usuario, intercambia el código y guarda los tokens cifrados.
/// Siempre redirige a `/configuracion/integraciones` (`?connected=<provider>` o `?error=<código>`).
#[utoipa::path(get, path = "/integrations/{provider}/callback", tag = TAG,
    params(("provider" = ProviderKind, Path, description = "github | gitlab"), CallbackQuery),
    responses((status = 303, description = "Redirección a la página de integraciones"), (status = 401), (status = 403), (status = 404)))]
async fn callback(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(provider): Path<String>,
    Query(q): Query<CallbackQuery>,
    jar: CookieJar,
) -> AppResult<(CookieJar, Redirect)> {
    let kind = parse_provider(&provider)?;
    require_browser_session(&p)?;
    authorize_link(&p)?;
    let cookie_value = jar.get(oauth::STATE_COOKIE).map(|c| c.value().to_owned());
    let jar = jar.remove(Cookie::build(oauth::STATE_COOKIE).path(oauth::STATE_COOKIE_PATH));

    if q.error.is_some() {
        return Ok((jar, integrations_page(&state, "error=provider_denied")));
    }
    let (Some(code), Some(received_state)) = (q.code.as_deref(), q.state.as_deref()) else {
        return Ok((jar, integrations_page(&state, "error=missing_params")));
    };
    if code.is_empty() || code.len() > 512 {
        return Ok((jar, integrations_page(&state, "error=missing_params")));
    }
    let Some(verifier) = oauth::verify_state(
        &state,
        cookie_value.as_deref(),
        kind,
        received_state,
        &p.user_id,
    ) else {
        return Ok((jar, integrations_page(&state, "error=invalid_state")));
    };
    let ep = endpoints(&state, kind)?;
    let tokens = match oauth::exchange_code(&state, &ep, code, &verifier).await {
        Ok(t) => t,
        Err(GitError::Upstream(e)) => {
            tracing::warn!(provider = kind.as_str(), error = %e, "intercambio de código OAuth fallido");
            return Ok((jar, integrations_page(&state, "error=token_exchange")));
        }
        Err(GitError::NotConfigured(_)) => {
            return Ok((jar, integrations_page(&state, "error=not_configured")));
        }
        Err(_) => return Ok((jar, integrations_page(&state, "error=token_exchange"))),
    };
    let (account_id, _login) = match GitClient::new(&ep, &tokens.access).whoami().await {
        Ok(v) => v,
        Err(e) => {
            tracing::warn!(provider = kind.as_str(), error = %e, "no se pudo leer el usuario del proveedor");
            return Ok((jar, integrations_page(&state, "error=token_exchange")));
        }
    };
    match oauth::store_link(&state, &ep, &p.user_id, &account_id, &tokens).await? {
        oauth::LinkOutcome::Linked => {
            let mut tx = state.pool.begin().await?;
            activity::record(
                &mut tx,
                &p,
                Entry {
                    entity_type: "user",
                    entity_id: &p.user_id,
                    action: "integration_linked",
                    before: None,
                    after: Some(
                        json!({ "provider": kind.as_str(), "providerAccountId": account_id }),
                    ),
                    reason: None,
                },
            )
            .await?;
            tx.commit().await?;
            Ok((
                jar,
                integrations_page(&state, &format!("connected={}", kind.as_str())),
            ))
        }
        oauth::LinkOutcome::LinkedToOtherUser => {
            Ok((jar, integrations_page(&state, "error=account_in_use")))
        }
    }
}

/// Desvincula la cuenta del proveedor (revoca el token en el proveedor, mejor esfuerzo).
#[utoipa::path(delete, path = "/integrations/{provider}", tag = TAG,
    params(("provider" = ProviderKind, Path, description = "github | gitlab")),
    responses((status = 204), (status = 401), (status = 403), (status = 404)))]
async fn unlink(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(provider): Path<String>,
) -> AppResult<StatusCode> {
    let kind = parse_provider(&provider)?;
    can(
        &p,
        Action::Update,
        &Resource::User {
            org_id: p.org_id.clone(),
            user_id: p.user_id.clone(),
        },
    )?;
    let ep = endpoints(&state, kind)?;
    let mut tx = state.pool.begin().await?;
    let removed: Vec<(String, Option<String>)> = sqlx::query_as(
        "DELETE FROM oauth_accounts WHERE user_id = $1 AND provider = $2
         RETURNING provider_account_id, access_token_enc",
    )
    .bind(&p.user_id)
    .bind(kind.as_str())
    .fetch_all(&mut *tx)
    .await?;
    if removed.is_empty() {
        return Err(AppError::NotFound);
    }
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "user",
            entity_id: &p.user_id,
            action: "integration_unlinked",
            before: Some(json!({ "provider": kind.as_str(), "providerAccountId": removed[0].0 })),
            after: None,
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    for (_, enc) in removed {
        if let Some(token) = enc.and_then(|e| state.keyring.decrypt(&e).ok()) {
            oauth::revoke_token(&ep, &token).await;
        }
    }
    Ok(StatusCode::NO_CONTENT)
}

// ───────────────────────── Repositorio por proceso ─────────────────────────

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RepoBindingInput {
    pub provider: ProviderKind,
    /// `dueño/repositorio` (GitLab: `grupo/subgrupo/proyecto`).
    pub repo_full_name: String,
    /// Rama a sincronizar. Por defecto, la rama por defecto del repositorio.
    pub default_branch: Option<String>,
    /// Carpeta base relativa a la raíz del repo (sin `..` ni `/` inicial).
    pub base_path: Option<String>,
    /// Debe coincidir con el servidor configurado del proveedor (no se aceptan otros hosts).
    pub base_url: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CodeBlockStatus {
    pub id: String,
    pub path: Option<String>,
    pub last_sha: Option<String>,
    pub last_commit_sha: Option<String>,
    /// sha del archivo en la rama (si se consultó el proveedor).
    pub remote_sha: Option<String>,
    /// `true` si el archivo remoto difiere del último sincronizado; `null` si no se pudo saber.
    pub stale: Option<bool>,
    pub error: Option<String>,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RepoBindingDto {
    pub id: String,
    pub process_id: String,
    pub provider: ProviderKind,
    pub base_url: Option<String>,
    pub repo_full_name: String,
    pub default_branch: String,
    pub base_path: String,
    pub webhook_active: bool,
    pub webhook_id: Option<String>,
    pub created_by: Option<String>,
    /// ¿Se consultó el proveedor para calcular `stale`?
    pub remote_checked: bool,
    pub code_blocks: Vec<CodeBlockStatus>,
}

impl RepoBindingDto {
    fn from_binding(b: &Binding) -> Self {
        Self {
            id: b.id.clone(),
            process_id: b.process_id.clone(),
            provider: b.kind(),
            base_url: b.base_url.clone(),
            repo_full_name: b.repo_full_name.clone(),
            default_branch: b.default_branch.clone(),
            base_path: b.base_path.clone(),
            webhook_active: b.webhook_active,
            webhook_id: b.webhook_id.clone(),
            created_by: b.created_by.clone(),
            remote_checked: false,
            code_blocks: Vec::new(),
        }
    }
}

fn binding_public_json(b: &Binding) -> serde_json::Value {
    json!({
        "provider": b.provider,
        "repoFullName": b.repo_full_name,
        "defaultBranch": b.default_branch,
        "basePath": b.base_path,
        "webhookActive": b.webhook_active,
    })
}

#[derive(Deserialize, IntoParams)]
pub struct BindingQuery {
    /// Consultar al proveedor si los bloques están desactualizados (por defecto `true`).
    pub remote: Option<bool>,
}

/// Repositorio vinculado al proceso y estado de cada bloque de código.
#[utoipa::path(get, path = "/processes/{id}/repo-binding", tag = TAG,
    params(("id" = String, Path), BindingQuery),
    responses((status = 200, body = RepoBindingDto), (status = 401), (status = 404)))]
async fn get_binding(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Query(q): Query<BindingQuery>,
) -> AppResult<Json<RepoBindingDto>> {
    authorize_process(&state, &p, &id, Action::Read).await?;
    let b = binding_or_404(&state, &p.org_id, &id).await?;
    let mut dto = RepoBindingDto::from_binding(&b);
    let blocks: Vec<BlockShaRow> = sqlx::query_as(
        "SELECT id, path, last_sha, last_commit_sha FROM process_code_blocks
          WHERE process_id = $1 ORDER BY position, id LIMIT $2",
    )
    .bind(&id)
    .bind(gsync::MAX_BLOCKS)
    .fetch_all(&state.pool)
    .await?;

    let ep = endpoints(&state, b.kind())?;
    let token = if q.remote.unwrap_or(true) {
        oauth::access_token(&state, &ep, &p.user_id).await.ok()
    } else {
        None
    };
    dto.remote_checked = token.is_some();
    for (bid, path, last_sha, last_commit_sha) in blocks {
        let mut st = CodeBlockStatus {
            id: bid,
            path: path.clone(),
            last_sha,
            last_commit_sha,
            remote_sha: None,
            stale: None,
            error: None,
        };
        if let (Some(token), Some(path)) =
            (token.as_deref(), path.as_deref().filter(|s| !s.is_empty()))
        {
            match git::join_repo_path(&b.base_path, path) {
                Err(e) => st.error = Some(e.to_string()),
                Ok(full) => {
                    match GitClient::new(&ep, token)
                        .file_sha(&b.repo_full_name, &full, &b.default_branch)
                        .await
                    {
                        Ok(sha) => {
                            st.stale = Some(st.last_sha.as_deref() != Some(sha.as_str()));
                            st.remote_sha = Some(sha);
                        }
                        Err(e) => st.error = Some(e.to_string()),
                    }
                }
            }
        }
        dto.code_blocks.push(st);
    }
    Ok(Json(dto))
}

/// Vincula (o cambia) el repositorio del proceso. Requiere cuenta del proveedor vinculada y
/// acceso al repositorio (se verifica con la API del proveedor).
#[utoipa::path(put, path = "/processes/{id}/repo-binding", tag = TAG,
    params(("id" = String, Path)), request_body = RepoBindingInput,
    responses((status = 200, body = RepoBindingDto), (status = 400), (status = 401), (status = 403), (status = 404)))]
async fn put_binding(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Json(input): Json<RepoBindingInput>,
) -> AppResult<Json<RepoBindingDto>> {
    authorize_process(&state, &p, &id, Action::Update).await?;
    let kind = input.provider;
    let repo = input.repo_full_name.trim().to_string();
    validate_repo_full_name(kind, &repo)?;
    let base_path =
        git::normalize_repo_path(input.base_path.as_deref().unwrap_or("").trim(), true)?;
    if let Some(branch) = input.default_branch.as_deref() {
        validate_branch(branch)?;
    }
    let ep = endpoints(&state, kind)?;
    let base_url = match input
        .base_url
        .as_deref()
        .map(|s| s.trim().trim_end_matches('/'))
    {
        None | Some("") => None,
        Some(u) if u == ep.web_base_str() => Some(u.to_string()),
        Some(_) => {
            return Err(AppError::bad_request(format!(
                "baseUrl debe ser el servidor de {} configurado ({})",
                kind.label(),
                ep.web_base_str()
            )));
        }
    };

    let token = oauth::access_token(&state, &ep, &p.user_id).await?;
    let client = GitClient::new(&ep, &token);
    let remote = client.get_repo(&repo).await.map_err(|e| match e {
        GitError::NotFound | GitError::Forbidden => {
            AppError::bad_request("no se encontró el repositorio o tu cuenta no tiene acceso")
        }
        other => other.into(),
    })?;
    let canonical = if validate_repo_full_name(kind, &remote.full_name).is_ok()
        && remote.full_name.eq_ignore_ascii_case(&repo)
    {
        remote.full_name
    } else {
        repo
    };
    let branch = match input.default_branch {
        Some(b) => b,
        None => remote
            .default_branch
            .filter(|b| validate_branch(b).is_ok())
            .unwrap_or_else(|| "main".into()),
    };

    let mut tx = state.pool.begin().await?;
    let r: AppResult<_> = async {
        // Bloquea el proceso para serializar cambios de binding.
        sqlx::query("SELECT 1 FROM processes WHERE id = $1 AND org_id = $2 FOR UPDATE")
            .bind(&id)
            .bind(&p.org_id)
            .fetch_one(&mut *tx)
            .await?;
        let old = gsync::load_binding(&mut tx, &p.org_id, &id).await?;
        let repo_changed = old
            .as_ref()
            .is_some_and(|o| o.provider != kind.as_str() || o.repo_full_name != canonical);
        sqlx::query(
            "INSERT INTO repo_bindings (process_id, provider, base_url, repo_full_name, default_branch, base_path, created_by)
             VALUES ($1, $2, $3, $4, $5, $6, $7)
             ON CONFLICT (process_id) DO UPDATE SET
               provider = EXCLUDED.provider, base_url = EXCLUDED.base_url,
               repo_full_name = EXCLUDED.repo_full_name, default_branch = EXCLUDED.default_branch,
               base_path = EXCLUDED.base_path, created_by = EXCLUDED.created_by,
               webhook_id = CASE WHEN $8 THEN NULL ELSE repo_bindings.webhook_id END,
               webhook_secret_enc = CASE WHEN $8 THEN NULL ELSE repo_bindings.webhook_secret_enc END,
               webhook_active = CASE WHEN $8 THEN false ELSE repo_bindings.webhook_active END",
        )
        .bind(&id)
        .bind(kind.as_str())
        .bind(&base_url)
        .bind(&canonical)
        .bind(&branch)
        .bind(&base_path)
        .bind(&p.user_id)
        .bind(repo_changed)
        .execute(&mut *tx)
        .await?;
        let new = gsync::load_binding(&mut tx, &p.org_id, &id)
            .await?
            .ok_or_else(|| {
                AppError::Internal(anyhow::anyhow!("binding recién creado no encontrado"))
            })?;
        activity::record(
            &mut tx,
            &p,
            Entry {
                entity_type: "process",
                entity_id: &id,
                action: "repo_bound",
                before: old.as_ref().map(binding_public_json),
                after: Some(binding_public_json(&new)),
                reason: None,
            },
        )
        .await?;
        Ok((old, new, repo_changed))
    }
    .await;
    let (old, new, repo_changed) = finish_tx(tx, r).await?;

    // El webhook del repositorio anterior ya no sirve: eliminarlo (mejor esfuerzo).
    if repo_changed && let Some(o) = old {
        remove_webhook_best_effort(&state, &o, &p.user_id).await;
    }
    Ok(Json(RepoBindingDto::from_binding(&new)))
}

/// Elimina el webhook del proveedor con el token del usuario actual o, si no tiene,
/// con el de quien configuró el binding. Nunca falla.
async fn remove_webhook_best_effort(state: &AppState, b: &Binding, user_id: &str) {
    let Some(hook_id) = b.webhook_id.as_deref() else {
        return;
    };
    let Ok(ep) = endpoints(state, b.kind()) else {
        return;
    };
    let mut token = oauth::access_token(state, &ep, user_id).await.ok();
    if token.is_none()
        && let Some(owner) = b.created_by.as_deref()
    {
        token = oauth::access_token(state, &ep, owner).await.ok();
    }
    let Some(token) = token else {
        tracing::warn!(binding_id = %b.id, "no hay token para eliminar el webhook del proveedor");
        return;
    };
    if let Err(e) = GitClient::new(&ep, &token)
        .delete_webhook(&b.repo_full_name, hook_id)
        .await
    {
        tracing::warn!(binding_id = %b.id, error = %e, "no se pudo eliminar el webhook del proveedor");
    }
}

/// Desvincula el repositorio (elimina el webhook del proveedor, mejor esfuerzo).
#[utoipa::path(delete, path = "/processes/{id}/repo-binding", tag = TAG,
    params(("id" = String, Path)),
    responses((status = 204), (status = 401), (status = 403), (status = 404)))]
async fn delete_binding(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<StatusCode> {
    authorize_process(&state, &p, &id, Action::Update).await?;
    let mut tx = state.pool.begin().await?;
    let Some(b) = gsync::load_binding(&mut tx, &p.org_id, &id).await? else {
        return Err(AppError::NotFound);
    };
    sqlx::query("DELETE FROM repo_bindings WHERE id = $1")
        .bind(&b.id)
        .execute(&mut *tx)
        .await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "process",
            entity_id: &id,
            action: "repo_unbound",
            before: Some(binding_public_json(&b)),
            after: None,
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    remove_webhook_best_effort(&state, &b, &p.user_id).await;
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct WebhookDto {
    pub webhook_id: String,
    pub active: bool,
    pub callback_url: String,
}

/// Crea (o recrea) el webhook de push en el proveedor con un secreto aleatorio nuevo
/// (guardado cifrado; no se devuelve). Requiere `public_url` https.
#[utoipa::path(post, path = "/processes/{id}/repo-binding/webhook", tag = TAG,
    params(("id" = String, Path)),
    responses((status = 201, body = WebhookDto), (status = 400), (status = 401), (status = 403), (status = 404)))]
async fn create_webhook(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<(StatusCode, Json<WebhookDto>)> {
    authorize_process(&state, &p, &id, Action::Update).await?;
    let b = binding_or_404(&state, &p.org_id, &id).await?;
    if !state.config.is_https() {
        return Err(AppError::bad_request(
            "para recibir webhooks, la URL pública de Kimeku (public_url) debe ser https y accesible \
             desde internet; GitHub/GitLab no pueden llamar a localhost ni a http. Mientras tanto, \
             usa «Sincronizar» manualmente",
        ));
    }
    let kind = b.kind();
    let ep = endpoints(&state, kind)?;
    let token = oauth::access_token(&state, &ep, &p.user_id).await?;
    let client = GitClient::new(&ep, &token);
    if let Some(old) = b.webhook_id.as_deref()
        && let Err(e) = client.delete_webhook(&b.repo_full_name, old).await
    {
        tracing::warn!(binding_id = %b.id, error = %e, "no se pudo eliminar el webhook anterior");
    }
    let callback_url = format!(
        "{}/api/integrations/webhooks/{}",
        state.config.public_url.trim_end_matches('/'),
        kind.as_str()
    );
    let secret = zeroize::Zeroizing::new(generate_secret(64, SecretFormat::Hex));
    let hook_id = client
        .create_push_webhook(&b.repo_full_name, &callback_url, &secret, &b.default_branch)
        .await?;
    let secret_enc = state
        .keyring
        .encrypt(&secret)
        .map_err(|e| AppError::Internal(anyhow::anyhow!("cifrar secreto: {e}")))?;
    let mut tx = state.pool.begin().await?;
    sqlx::query(
        "UPDATE repo_bindings SET webhook_id = $2, webhook_secret_enc = $3, webhook_active = true, created_by = $4
          WHERE id = $1",
    )
    .bind(&b.id)
    .bind(&hook_id)
    .bind(&secret_enc)
    .bind(&p.user_id)
    .execute(&mut *tx)
    .await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "process",
            entity_id: &id,
            action: "repo_webhook_created",
            before: None,
            after: Some(json!({ "provider": kind.as_str(), "repoFullName": b.repo_full_name, "webhookId": hook_id })),
            reason: None,
        },
    )
    .await?;
    tx.commit().await?;
    Ok((
        StatusCode::CREATED,
        Json(WebhookDto {
            webhook_id: hook_id,
            active: true,
            callback_url,
        }),
    ))
}

/// Sincroniza los bloques de código desde la rama del repositorio. Si cambia el contenido,
/// guarda una versión del proceso y registra `synced`.
#[utoipa::path(post, path = "/processes/{id}/repo-binding/sync", tag = TAG,
    params(("id" = String, Path)),
    responses((status = 200, body = SyncOutcome), (status = 400), (status = 401), (status = 403), (status = 404)))]
async fn sync_binding(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
) -> AppResult<Json<SyncOutcome>> {
    authorize_process(&state, &p, &id, Action::Update).await?;
    let b = binding_or_404(&state, &p.org_id, &id).await?;
    let ep = endpoints(&state, b.kind())?;
    let token = oauth::access_token(&state, &ep, &p.user_id).await?;
    let client = GitClient::new(&ep, &token);
    let outcome = gsync::sync_binding(&state, &b, &client, Actor::User(&p), None).await?;
    Ok(Json(outcome))
}

#[derive(Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CommitInput {
    pub code_block_id: String,
    /// Mensaje del commit (1–500 caracteres).
    pub message: String,
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommitDto {
    pub code_block_id: String,
    pub sha: String,
    pub commit_sha: String,
}

/// Sube el código guardado de un bloque al repositorio (concurrencia optimista con el último
/// sha sincronizado: si el archivo cambió en el repo responde 409).
#[utoipa::path(post, path = "/processes/{id}/repo-binding/commit", tag = TAG,
    params(("id" = String, Path)), request_body = CommitInput,
    responses((status = 200, body = CommitDto), (status = 400), (status = 401), (status = 403), (status = 404), (status = 409)))]
async fn commit_block(
    State(state): State<AppState>,
    Auth(p): Auth,
    Path(id): Path<String>,
    Json(input): Json<CommitInput>,
) -> AppResult<Json<CommitDto>> {
    authorize_process(&state, &p, &id, Action::Update).await?;
    let message = input.message.trim();
    if message.is_empty()
        || message.chars().count() > 500
        || message.chars().any(|c| c.is_control() && c != '\n')
    {
        return Err(AppError::bad_request(
            "el mensaje del commit debe tener entre 1 y 500 caracteres",
        ));
    }
    let b = binding_or_404(&state, &p.org_id, &id).await?;
    let block: Option<CommitBlockRow> = sqlx::query_as(
        "SELECT path, cached_code, last_sha, last_commit_sha FROM process_code_blocks
          WHERE id = $1 AND process_id = $2",
    )
    .bind(&input.code_block_id)
    .bind(&id)
    .fetch_optional(&state.pool)
    .await?;
    let Some((path, code, last_sha, last_commit)) = block else {
        return Err(AppError::NotFound);
    };
    let Some(path) = path.filter(|p| !p.is_empty()) else {
        return Err(AppError::bad_request(
            "el bloque no tiene una ruta en el repositorio",
        ));
    };
    let full = git::join_repo_path(&b.base_path, &path)?;
    if code.len() > git::client::MAX_FILE {
        return Err(GitError::TooLarge.into());
    }
    let ep = endpoints(&state, b.kind())?;
    let token = oauth::access_token(&state, &ep, &p.user_id).await?;
    let res = GitClient::new(&ep, &token)
        .write_file(
            &b.repo_full_name,
            FileWrite {
                path: &full,
                branch: &b.default_branch,
                content: &code,
                message,
                prev_sha: last_sha.as_deref(),
                prev_commit: last_commit.as_deref(),
            },
        )
        .await?;

    let mut tx = state.pool.begin().await?;
    sqlx::query("UPDATE process_code_blocks SET last_sha = $2, last_commit_sha = $3 WHERE id = $1")
        .bind(&input.code_block_id)
        .bind(&res.sha)
        .bind(&res.commit_sha)
        .execute(&mut *tx)
        .await?;
    activity::record(
        &mut tx,
        &p,
        Entry {
            entity_type: "process",
            entity_id: &id,
            action: "code_committed",
            before: Some(json!({ "codeBlockId": input.code_block_id, "lastSha": last_sha, "lastCommitSha": last_commit })),
            after: Some(json!({
                "codeBlockId": input.code_block_id, "provider": b.provider, "repoFullName": b.repo_full_name,
                "branch": b.default_branch, "path": full, "lastSha": res.sha, "lastCommitSha": res.commit_sha,
            })),
            reason: Some(message),
        },
    )
    .await?;
    tx.commit().await?;
    Ok(Json(CommitDto {
        code_block_id: input.code_block_id,
        sha: res.sha,
        commit_sha: res.commit_sha,
    }))
}

// ───────────────────────── Webhooks entrantes ─────────────────────────

/// Push de GitHub (`X-Hub-Signature-256`, HMAC-SHA256 del cuerpo).
#[utoipa::path(post, path = "/integrations/webhooks/github", tag = TAG,
    request_body(content = String, content_type = "application/json"),
    responses((status = 202, description = "Aceptado: sincronización en curso"), (status = 204, description = "Evento ignorado"),
              (status = 401, description = "Firma inválida"), (status = 413)))]
async fn webhook_github(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    body: Body,
) -> Response {
    inbound(state, ip, ProviderKind::Github, headers, body).await
}

/// Push de GitLab (`X-Gitlab-Token`).
#[utoipa::path(post, path = "/integrations/webhooks/gitlab", tag = TAG,
    request_body(content = String, content_type = "application/json"),
    responses((status = 202, description = "Aceptado: sincronización en curso"), (status = 204, description = "Evento ignorado"),
              (status = 401, description = "Token inválido"), (status = 413)))]
async fn webhook_gitlab(
    State(state): State<AppState>,
    ClientIp(ip): ClientIp,
    headers: HeaderMap,
    body: Body,
) -> Response {
    inbound(state, ip, ProviderKind::Gitlab, headers, body).await
}

fn header<'h>(headers: &'h HeaderMap, name: &str) -> Option<&'h str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// Peticiones por minuto e IP a los webhooks entrantes (por instancia).
pub const INBOUND_IP_RATE_LIMIT_PER_MIN: u32 = 120;
/// Bindings candidatos que se verifican por petición (un mismo repositorio rara vez está
/// vinculado a más procesos).
const MAX_CANDIDATES: i64 = 10;
/// Sincronizaciones por push en curso a la vez (por instancia).
pub const MAX_CONCURRENT_PUSH_SYNCS: usize = 4;
/// Sincronizaciones en espera de turno; por encima se responde 503.
const MAX_QUEUED_PUSH_SYNCS: usize = 64;
/// Tiempo durante el que se recuerda un id de entrega para descartar repeticiones.
const DELIVERY_TTL: Duration = Duration::from_secs(15 * 60);

fn inbound_ip_limiter() -> &'static WindowLimiter {
    static L: OnceLock<WindowLimiter> = OnceLock::new();
    L.get_or_init(|| {
        WindowLimiter::new(
            INBOUND_IP_RATE_LIMIT_PER_MIN,
            Duration::from_secs(60),
            10_000,
        )
    })
}

fn deliveries() -> &'static SeenSet {
    static S: OnceLock<SeenSet> = OnceLock::new();
    S.get_or_init(|| SeenSet::new(DELIVERY_TTL, 20_000))
}

fn push_sync_slots() -> &'static Arc<Semaphore> {
    static S: OnceLock<Arc<Semaphore>> = OnceLock::new();
    S.get_or_init(|| Arc::new(Semaphore::new(MAX_CONCURRENT_PUSH_SYNCS)))
}

static QUEUED_PUSH_SYNCS: AtomicUsize = AtomicUsize::new(0);

/// Limpia los límites de los webhooks entrantes (tests).
#[cfg(feature = "test-support")]
pub fn reset_inbound_limits() {
    inbound_ip_limiter().clear();
    deliveries().clear();
}

/// Procesa un webhook. Nunca revela si el repositorio está vinculado: sin binding o con firma
/// inválida responde igual (401 sin detalles).
///
/// Defensas: límite por IP antes de leer el cuerpo, como mucho [`MAX_CANDIDATES`] bindings
/// verificados, entregas repetidas (`X-GitHub-Delivery` / `X-Gitlab-Event-UUID`, ya
/// verificadas) descartadas con 202, y sincronizaciones acotadas por un semáforo.
async fn inbound(
    state: AppState,
    ip: Option<IpAddr>,
    kind: ProviderKind,
    headers: HeaderMap,
    body: Body,
) -> Response {
    let unauthorized = || AppError::Unauthorized.into_response();
    if let Some(ip) = ip
        && !inbound_ip_limiter().hit(&ip.to_string())
    {
        return AppError::TooManyRequests.into_response();
    }
    let Ok(bytes) = axum::body::to_bytes(body, webhook::MAX_BODY).await else {
        return AppError::PayloadTooLarge.into_response();
    };
    let Some(repo) = webhook::repo_full_name(kind, &bytes) else {
        return unauthorized();
    };
    let candidates: Vec<Binding> = match sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BINDING_COLUMNS} FROM repo_bindings b JOIN processes p ON p.id = b.process_id
          WHERE b.provider = $1 AND lower(b.repo_full_name) = lower($2)
            AND b.webhook_secret_enc IS NOT NULL AND b.webhook_active
          ORDER BY b.id LIMIT $3"
    )))
    .bind(kind.as_str())
    .bind(&repo)
    .bind(MAX_CANDIDATES)
    .fetch_all(&state.pool)
    .await
    {
        Ok(c) => c,
        Err(e) => return AppError::from(e).into_response(),
    };

    let sig = match kind {
        ProviderKind::Github => header(&headers, "x-hub-signature-256"),
        ProviderKind::Gitlab => header(&headers, "x-gitlab-token"),
    };
    // Verificar contra TODOS los candidatos (sin cortocircuito).
    let mut verified: Vec<Binding> = Vec::new();
    for b in candidates {
        let Some(secret) = b
            .webhook_secret_enc
            .as_deref()
            .and_then(|e| state.keyring.decrypt(e).ok())
        else {
            continue;
        };
        let ok = match kind {
            ProviderKind::Github => {
                webhook::verify_github_signature(secret.as_bytes(), &bytes, sig)
            }
            ProviderKind::Gitlab => webhook::verify_gitlab_token(secret.as_bytes(), sig),
        };
        if ok {
            verified.push(b);
        }
    }
    if verified.is_empty() {
        return unauthorized();
    }
    // Deduplicación de entregas (solo tras verificar la firma, para que nadie pueda
    // "gastar" un id ajeno). El id se asocia al proveedor y al repositorio.
    let delivery = match kind {
        ProviderKind::Github => header(&headers, "x-github-delivery"),
        ProviderKind::Gitlab => header(&headers, "x-gitlab-event-uuid"),
    }
    .filter(|d| !d.is_empty() && d.len() <= 100)
    .map(|d| format!("{}:{}:{d}", kind.as_str(), repo.to_ascii_lowercase()));
    if let Some(d) = &delivery
        && !deliveries().first_time(d)
    {
        return StatusCode::ACCEPTED.into_response();
    }

    let event = match kind {
        ProviderKind::Github => header(&headers, "x-github-event"),
        ProviderKind::Gitlab => header(&headers, "x-gitlab-event"),
    };
    let Some(push) = webhook::parse_push(kind, event, &bytes) else {
        return StatusCode::NO_CONTENT.into_response();
    };
    if push.is_deletion() {
        return StatusCode::NO_CONTENT.into_response();
    }
    let targets: Vec<Binding> = verified
        .into_iter()
        .filter(|b| push.branch() == Some(b.default_branch.as_str()))
        .collect();
    if targets.is_empty() {
        return StatusCode::NO_CONTENT.into_response();
    }
    let commit = push
        .after
        .filter(|a| a.len() <= 64 && a.chars().all(|c| c.is_ascii_hexdigit()));
    // Cola acotada: si hay demasiadas sincronizaciones esperando, 503 (el proveedor puede
    // reenviar la entrega) y se olvida el id para aceptar ese reenvío.
    let n = targets.len();
    if QUEUED_PUSH_SYNCS.fetch_add(n, Ordering::SeqCst) + n > MAX_QUEUED_PUSH_SYNCS {
        QUEUED_PUSH_SYNCS.fetch_sub(n, Ordering::SeqCst);
        if let Some(d) = &delivery {
            deliveries().forget(d);
        }
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    for b in targets {
        let state = state.clone();
        let commit = commit.clone();
        let slots = push_sync_slots().clone();
        tokio::spawn(async move {
            let permit = slots.acquire_owned().await;
            QUEUED_PUSH_SYNCS.fetch_sub(1, Ordering::SeqCst);
            let Ok(_permit) = permit else {
                return;
            };
            if let Err(e) = sync_from_push(&state, &b, commit.as_deref()).await {
                tracing::warn!(binding_id = %b.id, process_id = %b.process_id, error = %e, "sync por webhook fallida");
            }
        });
    }
    StatusCode::ACCEPTED.into_response()
}

/// Sincronización disparada por un push: usa el token de quien configuró el binding/webhook.
async fn sync_from_push(
    state: &AppState,
    b: &Binding,
    commit: Option<&str>,
) -> Result<(), GitError> {
    let ep = Endpoints::from_config(&state.config, b.kind())
        .map_err(|_| GitError::NotConfigured(b.kind().label()))?;
    let owner = b
        .created_by
        .as_deref()
        .ok_or(GitError::NotLinked(b.kind().label()))?;
    let token = oauth::access_token(state, &ep, owner).await?;
    let client = GitClient::new(&ep, &token);
    gsync::sync_binding(state, b, &client, Actor::System, commit).await?;
    Ok(())
}
