//! Llamadas a las APIs REST de GitHub y GitLab (solo a las bases configuradas).

use anyhow::anyhow;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use reqwest::{Method, RequestBuilder, Response, StatusCode};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::json;

use super::{Endpoints, GitError, ProviderKind, http};

/// Tamaño máximo de una respuesta del proveedor.
const MAX_RESPONSE: usize = 8 * 1024 * 1024;
/// Tamaño máximo de un archivo sincronizado.
pub const MAX_FILE: usize = 1024 * 1024;

/// Cliente autenticado contra un proveedor.
pub struct GitClient<'a> {
    pub ep: &'a Endpoints,
    token: &'a str,
}

/// Archivo leído del repositorio.
#[derive(Debug, Clone)]
pub struct RemoteFile {
    pub content: String,
    /// sha del blob (GitHub `sha`, GitLab `blob_id`).
    pub sha: String,
    /// Último commit que tocó el archivo en la rama.
    pub commit_sha: String,
}

/// Archivo a escribir (ver [`GitClient::write_file`]).
pub struct FileWrite<'r> {
    pub path: &'r str,
    pub branch: &'r str,
    pub content: &'r str,
    pub message: &'r str,
    pub prev_sha: Option<&'r str>,
    pub prev_commit: Option<&'r str>,
}

/// Resultado de escribir un archivo.
#[derive(Debug, Clone)]
pub struct WriteResult {
    pub sha: String,
    pub commit_sha: String,
}

#[derive(Debug, Clone)]
pub struct RemoteRepo {
    pub full_name: String,
    pub default_branch: Option<String>,
}

pub(crate) async fn read_limited(mut resp: Response, max: usize) -> Result<Vec<u8>, GitError> {
    if resp.content_length().is_some_and(|l| l as usize > max) {
        return Err(GitError::TooLarge);
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| GitError::Upstream(anyhow!("lectura de respuesta: {}", e.without_url())))?
    {
        if out.len() + chunk.len() > max {
            return Err(GitError::TooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

pub(crate) async fn json_body<T: DeserializeOwned>(resp: Response) -> Result<T, GitError> {
    let bytes = read_limited(resp, MAX_RESPONSE).await?;
    serde_json::from_slice(&bytes)
        .map_err(|e| GitError::Upstream(anyhow!("respuesta inválida: {e}")))
}

fn status_error(kind: ProviderKind, status: StatusCode) -> GitError {
    match status {
        StatusCode::UNAUTHORIZED => GitError::TokenRejected(kind.label()),
        StatusCode::FORBIDDEN => GitError::Forbidden,
        StatusCode::NOT_FOUND => GitError::NotFound,
        StatusCode::CONFLICT | StatusCode::UNPROCESSABLE_ENTITY => GitError::Conflict,
        s => GitError::Upstream(anyhow!("{} respondió {}", kind.label(), s.as_u16())),
    }
}

fn b64_decode_lenient(s: &str) -> Result<Vec<u8>, GitError> {
    let cleaned: String = s.chars().filter(|c| !c.is_ascii_whitespace()).collect();
    STANDARD
        .decode(cleaned)
        .map_err(|_| GitError::Upstream(anyhow!("contenido base64 inválido")))
}

impl<'a> GitClient<'a> {
    pub fn new(ep: &'a Endpoints, token: &'a str) -> Self {
        Self { ep, token }
    }

    fn req(&self, method: Method, url: url::Url) -> RequestBuilder {
        let b = http().request(method, url).bearer_auth(self.token);
        match self.ep.kind {
            ProviderKind::Github => b
                .header("Accept", "application/vnd.github+json")
                .header("X-GitHub-Api-Version", "2022-11-28"),
            ProviderKind::Gitlab => b.header("Accept", "application/json"),
        }
    }

    async fn send(&self, b: RequestBuilder) -> Result<Response, GitError> {
        // `without_url`: no exponer URLs en logs (no llevan secretos, pero sí rutas internas).
        b.send().await.map_err(|e| {
            GitError::Upstream(anyhow!(
                "petición a {}: {}",
                self.ep.kind.label(),
                e.without_url()
            ))
        })
    }

    async fn get_json<T: DeserializeOwned>(&self, url: url::Url) -> Result<T, GitError> {
        let resp = self.send(self.req(Method::GET, url)).await?;
        if !resp.status().is_success() {
            return Err(status_error(self.ep.kind, resp.status()));
        }
        json_body(resp).await
    }

    fn repo_segments(&self, repo: &str) -> Vec<String> {
        match self.ep.kind {
            ProviderKind::Github => {
                let mut v = vec!["repos".to_string()];
                v.extend(repo.split('/').map(str::to_owned));
                v
            }
            ProviderKind::Gitlab => vec!["projects".into(), repo.to_string()],
        }
    }

    fn api_url(&self, repo: &str, extra: &[&str]) -> url::Url {
        let segs = self.repo_segments(repo);
        let mut all: Vec<&str> = segs.iter().map(String::as_str).collect();
        all.extend_from_slice(extra);
        Endpoints::url(&self.ep.api, &all)
    }

    /// Id numérico (como texto) y login del dueño del token.
    pub async fn whoami(&self) -> Result<(String, String), GitError> {
        #[derive(Deserialize)]
        struct U {
            id: serde_json::Value,
            login: Option<String>,
            username: Option<String>,
        }
        let u: U = self
            .get_json(Endpoints::url(&self.ep.api, &["user"]))
            .await?;
        let id = match u.id {
            serde_json::Value::Number(n) => n.to_string(),
            serde_json::Value::String(s) if !s.is_empty() && s.len() <= 100 => s,
            _ => return Err(GitError::Upstream(anyhow!("id de usuario inválido"))),
        };
        Ok((id, u.login.or(u.username).unwrap_or_default()))
    }

    /// Verifica acceso al repositorio y devuelve su nombre canónico.
    pub async fn get_repo(&self, repo: &str) -> Result<RemoteRepo, GitError> {
        #[derive(Deserialize)]
        struct R {
            full_name: Option<String>,
            path_with_namespace: Option<String>,
            default_branch: Option<String>,
        }
        let r: R = self.get_json(self.api_url(repo, &[])).await?;
        let full_name = r
            .full_name
            .or(r.path_with_namespace)
            .unwrap_or_else(|| repo.to_string());
        Ok(RemoteRepo {
            full_name,
            default_branch: r.default_branch,
        })
    }

    pub async fn read_file(
        &self,
        repo: &str,
        path: &str,
        branch: &str,
    ) -> Result<RemoteFile, GitError> {
        match self.ep.kind {
            ProviderKind::Github => {
                #[derive(Deserialize)]
                struct C {
                    #[serde(rename = "type")]
                    kind: Option<String>,
                    content: Option<String>,
                    encoding: Option<String>,
                    sha: String,
                    size: Option<u64>,
                }
                let mut segs = vec!["contents"];
                segs.extend(path.split('/'));
                let mut url = self.api_url(repo, &segs);
                url.query_pairs_mut().append_pair("ref", branch);
                let c: C = self.get_json(url).await?;
                if c.kind.as_deref().is_some_and(|k| k != "file") {
                    return Err(GitError::Invalid("la ruta no es un archivo".into()));
                }
                if c.size.is_some_and(|s| s as usize > MAX_FILE)
                    || c.encoding.as_deref() == Some("none")
                {
                    return Err(GitError::TooLarge);
                }
                let raw = match c.encoding.as_deref() {
                    Some("base64") => b64_decode_lenient(c.content.as_deref().unwrap_or(""))?,
                    _ => c.content.unwrap_or_default().into_bytes(),
                };
                if raw.len() > MAX_FILE {
                    return Err(GitError::TooLarge);
                }
                let content = String::from_utf8(raw)
                    .map_err(|_| GitError::Invalid("el archivo no es texto UTF-8".into()))?;
                // Último commit que tocó el archivo.
                #[derive(Deserialize)]
                struct Commit {
                    sha: String,
                }
                let mut curl = self.api_url(repo, &["commits"]);
                curl.query_pairs_mut()
                    .append_pair("path", path)
                    .append_pair("sha", branch)
                    .append_pair("per_page", "1");
                let commits: Vec<Commit> = self.get_json(curl).await?;
                Ok(RemoteFile {
                    content,
                    sha: c.sha,
                    commit_sha: commits
                        .into_iter()
                        .next()
                        .map(|c| c.sha)
                        .unwrap_or_default(),
                })
            }
            ProviderKind::Gitlab => {
                #[derive(Deserialize)]
                struct F {
                    content: String,
                    encoding: Option<String>,
                    blob_id: String,
                    last_commit_id: String,
                    size: Option<u64>,
                }
                let mut url = self.api_url(repo, &["repository", "files", path]);
                url.query_pairs_mut().append_pair("ref", branch);
                let f: F = self.get_json(url).await?;
                if f.size.is_some_and(|s| s as usize > MAX_FILE) {
                    return Err(GitError::TooLarge);
                }
                let raw = match f.encoding.as_deref() {
                    Some("base64") => b64_decode_lenient(&f.content)?,
                    _ => f.content.into_bytes(),
                };
                if raw.len() > MAX_FILE {
                    return Err(GitError::TooLarge);
                }
                let content = String::from_utf8(raw)
                    .map_err(|_| GitError::Invalid("el archivo no es texto UTF-8".into()))?;
                Ok(RemoteFile {
                    content,
                    sha: f.blob_id,
                    commit_sha: f.last_commit_id,
                })
            }
        }
    }

    /// Solo el sha del blob (para saber si un bloque está desactualizado).
    pub async fn file_sha(&self, repo: &str, path: &str, branch: &str) -> Result<String, GitError> {
        #[derive(Deserialize)]
        struct S {
            sha: Option<String>,
            blob_id: Option<String>,
        }
        let mut url = match self.ep.kind {
            ProviderKind::Github => {
                let mut segs = vec!["contents"];
                segs.extend(path.split('/'));
                self.api_url(repo, &segs)
            }
            ProviderKind::Gitlab => self.api_url(repo, &["repository", "files", path]),
        };
        url.query_pairs_mut().append_pair("ref", branch);
        let s: S = self.get_json(url).await?;
        s.sha
            .or(s.blob_id)
            .ok_or_else(|| GitError::Upstream(anyhow!("respuesta sin sha")))
    }

    /// Escribe un archivo con concurrencia optimista.
    /// - GitHub: `prev_sha` = sha del blob conocido (si no hay, se crea el archivo).
    /// - GitLab: `prev_commit` = último commit conocido del archivo (`last_commit_id`).
    pub async fn write_file(&self, repo: &str, w: FileWrite<'_>) -> Result<WriteResult, GitError> {
        let FileWrite {
            path,
            branch,
            content,
            message,
            prev_sha,
            prev_commit,
        } = w;
        match self.ep.kind {
            ProviderKind::Github => {
                let mut segs = vec!["contents"];
                segs.extend(path.split('/'));
                let mut body = json!({
                    "message": message,
                    "content": STANDARD.encode(content.as_bytes()),
                    "branch": branch,
                });
                if let Some(sha) = prev_sha {
                    body["sha"] = json!(sha);
                }
                let resp = self
                    .send(self.req(Method::PUT, self.api_url(repo, &segs)).json(&body))
                    .await?;
                if !resp.status().is_success() {
                    return Err(status_error(self.ep.kind, resp.status()));
                }
                #[derive(Deserialize)]
                struct Sha {
                    sha: String,
                }
                #[derive(Deserialize)]
                struct Put {
                    content: Sha,
                    commit: Sha,
                }
                let p: Put = json_body(resp).await?;
                Ok(WriteResult {
                    sha: p.content.sha,
                    commit_sha: p.commit.sha,
                })
            }
            ProviderKind::Gitlab => {
                let mut body = json!({
                    "branch": branch,
                    "content": content,
                    "commit_message": message,
                    "encoding": "text",
                });
                let method = if prev_sha.is_some() || prev_commit.is_some() {
                    if let Some(c) = prev_commit {
                        body["last_commit_id"] = json!(c);
                    }
                    Method::PUT
                } else {
                    Method::POST
                };
                let resp = self
                    .send(
                        self.req(method, self.api_url(repo, &["repository", "files", path]))
                            .json(&body),
                    )
                    .await?;
                let status = resp.status();
                if !status.is_success() {
                    // GitLab responde 400 cuando `last_commit_id` no coincide o el archivo ya existe.
                    if status == StatusCode::BAD_REQUEST {
                        return Err(GitError::Conflict);
                    }
                    return Err(status_error(self.ep.kind, status));
                }
                let fresh = self.read_file(repo, path, branch).await?;
                Ok(WriteResult {
                    sha: fresh.sha,
                    commit_sha: fresh.commit_sha,
                })
            }
        }
    }

    /// Crea un webhook de push. Devuelve su id.
    pub async fn create_push_webhook(
        &self,
        repo: &str,
        callback_url: &str,
        secret: &str,
        branch: &str,
    ) -> Result<String, GitError> {
        let (url, body) = match self.ep.kind {
            ProviderKind::Github => (
                self.api_url(repo, &["hooks"]),
                json!({
                    "name": "web",
                    "active": true,
                    "events": ["push"],
                    "config": {
                        "url": callback_url,
                        "content_type": "json",
                        "secret": secret,
                        "insecure_ssl": "0",
                    }
                }),
            ),
            ProviderKind::Gitlab => (
                self.api_url(repo, &["hooks"]),
                json!({
                    "url": callback_url,
                    "push_events": true,
                    "push_events_branch_filter": branch,
                    "token": secret,
                    "enable_ssl_verification": true,
                }),
            ),
        };
        let resp = self.send(self.req(Method::POST, url).json(&body)).await?;
        if !resp.status().is_success() {
            return Err(status_error(self.ep.kind, resp.status()));
        }
        #[derive(Deserialize)]
        struct H {
            id: serde_json::Value,
        }
        let h: H = json_body(resp).await?;
        match h.id {
            serde_json::Value::Number(n) => Ok(n.to_string()),
            serde_json::Value::String(s) if s.len() <= 64 => Ok(s),
            _ => Err(GitError::Upstream(anyhow!("id de webhook inválido"))),
        }
    }

    /// Elimina un webhook (404 se considera eliminado).
    pub async fn delete_webhook(&self, repo: &str, hook_id: &str) -> Result<(), GitError> {
        if hook_id.is_empty()
            || hook_id.len() > 64
            || !hook_id.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return Ok(());
        }
        let resp = self
            .send(self.req(Method::DELETE, self.api_url(repo, &["hooks", hook_id])))
            .await?;
        let s = resp.status();
        if s.is_success() || s == StatusCode::NOT_FOUND {
            Ok(())
        } else {
            Err(status_error(self.ep.kind, s))
        }
    }
}
