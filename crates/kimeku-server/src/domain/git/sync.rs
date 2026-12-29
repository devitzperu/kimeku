//! Sincronización de bloques de código con el repositorio vinculado y commits de vuelta.
//!
//! Cuando el contenido de algún bloque cambia por la sincronización:
//! 1. se guarda una instantánea completa del proceso **antes** del cambio en
//!    `process_versions` (versión actual; si ya existe una instantánea de esa versión se conserva),
//! 2. se actualizan `cached_code` / `last_sha` / `last_commit_sha`,
//! 3. se incrementa `processes.version`,
//! 4. se registra `synced` en `activity_log` (usuario o sistema),
//!
//! todo en la misma transacción y con la fila del proceso bloqueada.

use kimeku_authz::Principal;
use serde::Serialize;
use serde_json::{Value, json};
use sqlx::PgConnection;
use utoipa::ToSchema;

use super::client::{GitClient, RemoteFile};
use super::{GitError, ProviderKind, join_repo_path};
use crate::AppState;
use crate::activity::{self, Entry};
use crate::domain::flows::store::finish_tx;

/// (cached_code, last_sha, last_commit_sha, path)
type BlockRow = (String, Option<String>, Option<String>, Option<String>);

/// Máximo de bloques de código que se sincronizan por proceso.
pub const MAX_BLOCKS: i64 = 200;

/// Binding de un proceso con la organización del proceso.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct Binding {
    pub id: String,
    pub process_id: String,
    pub org_id: String,
    pub provider: String,
    pub base_url: Option<String>,
    pub repo_full_name: String,
    pub default_branch: String,
    pub base_path: String,
    pub webhook_id: Option<String>,
    pub webhook_secret_enc: Option<String>,
    pub webhook_active: bool,
    pub created_by: Option<String>,
}

impl Binding {
    pub fn kind(&self) -> ProviderKind {
        ProviderKind::parse(&self.provider).unwrap_or(ProviderKind::Github)
    }
}

pub const BINDING_COLUMNS: &str = "b.id, b.process_id, p.org_id, b.provider, b.base_url, b.repo_full_name,
     b.default_branch, b.base_path, b.webhook_id, b.webhook_secret_enc, b.webhook_active, b.created_by";

/// Binding del proceso `process_id` dentro de `org_id`.
pub async fn load_binding(
    conn: &mut PgConnection,
    org_id: &str,
    process_id: &str,
) -> sqlx::Result<Option<Binding>> {
    sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "SELECT {BINDING_COLUMNS} FROM repo_bindings b JOIN processes p ON p.id = b.process_id
          WHERE b.process_id = $1 AND p.org_id = $2"
    )))
    .bind(process_id)
    .bind(org_id)
    .fetch_optional(conn)
    .await
}

/// Quién dispara la sincronización.
#[derive(Clone, Copy)]
pub enum Actor<'a> {
    User(&'a Principal),
    /// Webhook de push (actor_kind = system).
    System,
}

/// Estado de un bloque tras sincronizar.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct BlockSync {
    pub code_block_id: String,
    pub path: Option<String>,
    /// `updated` | `unchanged` | `skipped` | `error`
    pub status: &'static str,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct SyncOutcome {
    /// ¿Cambió el contenido de algún bloque? (nueva versión del proceso)
    pub changed: bool,
    /// Versión del proceso tras la sincronización.
    pub version: i32,
    pub commit_sha: Option<String>,
    pub blocks: Vec<BlockSync>,
}

/// Instantánea completa del proceso (contenido + jerarquía + relaciones + bloques de código).
pub async fn process_snapshot(conn: &mut PgConnection, process_id: &str) -> sqlx::Result<Value> {
    sqlx::query_scalar(
        "SELECT jsonb_build_object(
            'id', p.id, 'title', p.title, 'description', p.description, 'steps', p.steps,
            'parentId', p.parent_id, 'position', p.position, 'version', p.version,
            'areaIds', COALESCE((SELECT jsonb_agg(a.area_id ORDER BY a.area_id) FROM process_areas a WHERE a.process_id = p.id), '[]'::jsonb),
            'clientIds', COALESCE((SELECT jsonb_agg(c.client_id ORDER BY c.client_id) FROM process_clients c WHERE c.process_id = p.id), '[]'::jsonb),
            'tagIds', COALESCE((SELECT jsonb_agg(t.tag_id ORDER BY t.tag_id) FROM process_tags t WHERE t.process_id = p.id), '[]'::jsonb),
            'codeBlocks', COALESCE((SELECT jsonb_agg(jsonb_build_object(
                    'id', cb.id, 'language', cb.language, 'path', cb.path, 'code', cb.cached_code,
                    'lastSha', cb.last_sha, 'lastCommitSha', cb.last_commit_sha,
                    'description', cb.description, 'position', cb.position) ORDER BY cb.position, cb.id)
                FROM process_code_blocks cb WHERE cb.process_id = p.id), '[]'::jsonb))
         FROM processes p WHERE p.id = $1",
    )
    .bind(process_id)
    .fetch_one(conn)
    .await
}

fn short(sha: &str) -> &str {
    &sha[..sha.len().min(12)]
}

/// Sincroniza todos los bloques con ruta del proceso vinculado desde la rama por defecto.
/// `commit_hint`: commit del push (webhook), para la nota de la versión.
pub async fn sync_binding(
    state: &AppState,
    binding: &Binding,
    client: &GitClient<'_>,
    actor: Actor<'_>,
    commit_hint: Option<&str>,
) -> Result<SyncOutcome, GitError> {
    let blocks: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT id, path FROM process_code_blocks WHERE process_id = $1 ORDER BY position, id LIMIT $2",
    )
    .bind(&binding.process_id)
    .bind(MAX_BLOCKS)
    .fetch_all(&state.pool)
    .await?;

    // 1) Leer del proveedor (fuera de la transacción).
    let mut results: Vec<BlockSync> = Vec::with_capacity(blocks.len());
    let mut fetched: Vec<(String, RemoteFile)> = Vec::new();
    for (id, path) in &blocks {
        let Some(path) = path.as_deref().filter(|p| !p.is_empty()) else {
            results.push(BlockSync {
                code_block_id: id.clone(),
                path: None,
                status: "skipped",
                error: None,
            });
            continue;
        };
        let full = match join_repo_path(&binding.base_path, path) {
            Ok(f) => f,
            Err(e) => {
                results.push(BlockSync {
                    code_block_id: id.clone(),
                    path: Some(path.to_string()),
                    status: "error",
                    error: Some(e.to_string()),
                });
                continue;
            }
        };
        match client
            .read_file(&binding.repo_full_name, &full, &binding.default_branch)
            .await
        {
            Ok(f) => fetched.push((id.clone(), f)),
            Err(e @ GitError::TokenRejected(_)) => return Err(e),
            Err(e) => {
                if let GitError::Upstream(err) = &e {
                    tracing::warn!(process_id = %binding.process_id, error = %err, "sync: error leyendo archivo");
                }
                results.push(BlockSync {
                    code_block_id: id.clone(),
                    path: Some(path.to_string()),
                    status: "error",
                    error: Some(e.to_string()),
                });
            }
        }
    }

    // 2) Aplicar en una transacción.
    let mut tx = state.pool.begin().await?;
    let r: Result<_, GitError> = async {
        let version: i32 = sqlx::query_scalar(
            "SELECT version FROM processes WHERE id = $1 AND org_id = $2 FOR UPDATE",
        )
        .bind(&binding.process_id)
        .bind(&binding.org_id)
        .fetch_one(&mut *tx)
        .await?;

        struct Change<'r> {
            id: &'r str,
            remote: &'r RemoteFile,
            content_changed: bool,
            before_sha: Option<String>,
            before_commit: Option<String>,
        }
        let mut changes: Vec<Change> = Vec::new();
        for (id, remote) in &fetched {
            let row: Option<BlockRow> = sqlx::query_as(
                "SELECT cached_code, last_sha, last_commit_sha, path FROM process_code_blocks
                  WHERE id = $1 AND process_id = $2 FOR UPDATE",
            )
            .bind(id)
            .bind(&binding.process_id)
            .fetch_optional(&mut *tx)
            .await?;
            let Some((cached, last_sha, last_commit, path)) = row else {
                continue; // borrado mientras tanto
            };
            let content_changed = cached != remote.content;
            let meta_changed = last_sha.as_deref() != Some(remote.sha.as_str())
                || last_commit.as_deref() != Some(remote.commit_sha.as_str());
            results.push(BlockSync {
                code_block_id: id.clone(),
                path,
                status: if content_changed {
                    "updated"
                } else {
                    "unchanged"
                },
                error: None,
            });
            if content_changed || meta_changed {
                changes.push(Change {
                    id,
                    remote,
                    content_changed,
                    before_sha: last_sha,
                    before_commit: last_commit,
                });
            }
        }

        let any_content = changes.iter().any(|c| c.content_changed);
        let commit_sha = commit_hint
            .map(str::to_owned)
            .or_else(|| {
                changes
                    .iter()
                    .find(|c| c.content_changed)
                    .map(|c| c.remote.commit_sha.clone())
            })
            .filter(|s| !s.is_empty());
        let kind = binding.kind();
        let note = format!(
            "Sincronizado desde {} {}",
            kind.label(),
            commit_sha.as_deref().map(short).unwrap_or("")
        )
        .trim_end()
        .to_string();

        let mut new_version = version;
        if any_content {
            let snapshot = process_snapshot(&mut tx, &binding.process_id).await?;
            let edited_by = match actor {
                Actor::User(p) => Some(p.user_id.as_str()),
                Actor::System => None,
            };
            sqlx::query(
                "INSERT INTO process_versions (process_id, version, data, note, edited_by)
                 VALUES ($1, $2, $3, $4, $5) ON CONFLICT (process_id, version) DO NOTHING",
            )
            .bind(&binding.process_id)
            .bind(version)
            .bind(&snapshot)
            .bind(&note)
            .bind(edited_by)
            .execute(&mut *tx)
            .await?;
        }

        for c in &changes {
            sqlx::query(
                "UPDATE process_code_blocks SET cached_code = $2, last_sha = $3, last_commit_sha = $4 WHERE id = $1",
            )
            .bind(c.id)
            .bind(&c.remote.content)
            .bind(&c.remote.sha)
            .bind(&c.remote.commit_sha)
            .execute(&mut *tx)
            .await?;
        }

        if any_content {
            new_version = match actor {
                Actor::User(p) => {
                    sqlx::query_scalar(
                        "UPDATE processes SET version = version + 1, updated_by = $2 WHERE id = $1 RETURNING version",
                    )
                    .bind(&binding.process_id)
                    .bind(&p.user_id)
                    .fetch_one(&mut *tx)
                    .await?
                }
                Actor::System => {
                    sqlx::query_scalar(
                        "UPDATE processes SET version = version + 1 WHERE id = $1 RETURNING version",
                    )
                    .bind(&binding.process_id)
                    .fetch_one(&mut *tx)
                    .await?
                }
            };
            let before = json!({
                "version": version,
                "codeBlocks": changes.iter().filter(|c| c.content_changed).map(|c| json!({
                    "id": c.id, "lastSha": c.before_sha, "lastCommitSha": c.before_commit,
                })).collect::<Vec<_>>(),
            });
            let after = json!({
                "version": new_version,
                "provider": kind.as_str(),
                "repo": binding.repo_full_name,
                "branch": binding.default_branch,
                "commitSha": commit_sha,
                "codeBlocks": changes.iter().filter(|c| c.content_changed).map(|c| json!({
                    "id": c.id, "lastSha": c.remote.sha, "lastCommitSha": c.remote.commit_sha,
                })).collect::<Vec<_>>(),
            });
            let entry = Entry {
                entity_type: "process",
                entity_id: &binding.process_id,
                action: "synced",
                before: Some(before),
                after: Some(after),
                reason: Some(&note),
            };
            match actor {
                Actor::User(p) => activity::record(&mut tx, p, entry).await?,
                Actor::System => activity::record_system(&mut tx, &binding.org_id, entry).await?,
            }
        }
        Ok((any_content, new_version, commit_sha))
    }
    .await;
    let (any_content, new_version, commit_sha) = finish_tx(tx, r).await?;

    Ok(SyncOutcome {
        changed: any_content,
        version: new_version,
        commit_sha,
        blocks: results,
    })
}
