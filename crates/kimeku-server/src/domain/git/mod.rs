//! Integración con GitHub y GitLab: vinculación de cuentas (OAuth + PKCE), repositorio
//! por proceso, sincronización de bloques de código, webhooks de push y commits de vuelta.
//!
//! Reglas de seguridad de este módulo:
//! - Las peticiones salientes van **solo** a las bases configuradas
//!   (`github_base_url`/`github_api_url`/`gitlab_base_url`); nunca a URLs que mande el usuario.
//!   El cliente HTTP propio no sigue redirecciones a otro host.
//! - Los tokens OAuth y los secretos de webhooks se guardan cifrados con el llavero
//!   (`enc:v2:...`) y nunca se registran ni se devuelven.
//! - Nombres de repositorio, ramas y rutas se validan (sin `..`, sin rutas absolutas,
//!   longitudes máximas) antes de construir cualquier URL.

pub mod client;
pub mod oauth;
pub mod sync;
pub mod webhook;

use std::sync::OnceLock;

use serde::{Deserialize, Serialize};
use url::Url;
use utoipa::ToSchema;

use crate::AppError;
use kimeku_core::Config;

/// Proveedor Git soportado.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ProviderKind {
    Github,
    Gitlab,
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 2] = [ProviderKind::Github, ProviderKind::Gitlab];

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "github" => Some(Self::Github),
            "gitlab" => Some(Self::Gitlab),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Gitlab => "gitlab",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Github => "GitHub",
            Self::Gitlab => "GitLab",
        }
    }

    /// Scopes OAuth mínimos.
    /// - GitHub: `repo` (leer repos privados, escribir archivos y administrar webhooks;
    ///   GitHub no ofrece un scope de solo lectura para repos privados).
    /// - GitLab: `api` (necesario para crear webhooks y hacer commits; incluye
    ///   `read_repository`/`write_repository`).
    pub fn oauth_scope(self) -> &'static str {
        match self {
            Self::Github => "repo",
            Self::Gitlab => "api",
        }
    }
}

/// Endpoints de un proveedor según la configuración.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub kind: ProviderKind,
    /// Base web (OAuth): `https://github.com` / `https://gitlab.com`.
    pub web: Url,
    /// Base de la API: `https://api.github.com` / `https://gitlab.com/api/v4`.
    pub api: Url,
    pub client_id: Option<String>,
    pub client_secret: Option<String>,
}

fn parse_base(raw: Option<&str>, default: &str) -> Result<Url, AppError> {
    let s = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(default);
    let s = s.trim_end_matches('/');
    let u = Url::parse(s)
        .map_err(|e| AppError::Internal(anyhow::anyhow!("URL de proveedor inválida: {e}")))?;
    if u.scheme() != "https" && u.scheme() != "http" {
        return Err(AppError::Internal(anyhow::anyhow!(
            "URL de proveedor inválida: esquema"
        )));
    }
    Ok(u)
}

impl Endpoints {
    pub fn from_config(cfg: &Config, kind: ProviderKind) -> Result<Self, AppError> {
        match kind {
            ProviderKind::Github => Ok(Self {
                kind,
                web: parse_base(cfg.github_base_url.as_deref(), "https://github.com")?,
                api: parse_base(cfg.github_api_url.as_deref(), "https://api.github.com")?,
                client_id: non_empty(&cfg.github_client_id),
                client_secret: non_empty(&cfg.github_client_secret),
            }),
            ProviderKind::Gitlab => {
                let web = parse_base(cfg.gitlab_base_url.as_deref(), "https://gitlab.com")?;
                let api = Url::parse(&format!("{}/api/v4", web.as_str().trim_end_matches('/')))
                    .map_err(|e| AppError::Internal(e.into()))?;
                Ok(Self {
                    kind,
                    web,
                    api,
                    client_id: non_empty(&cfg.gitlab_client_id),
                    client_secret: non_empty(&cfg.gitlab_client_secret),
                })
            }
        }
    }

    /// ¿Hay client id y secret configurados?
    pub fn is_configured(&self) -> bool {
        self.client_id.is_some() && self.client_secret.is_some()
    }

    /// Base web normalizada (sin `/` final), para comparar con `baseUrl` de un binding.
    pub fn web_base_str(&self) -> String {
        self.web.as_str().trim_end_matches('/').to_string()
    }

    /// URL `base + segmentos` (cada segmento se codifica; un `/` dentro de un segmento
    /// se convierte en `%2F`, que es lo que GitLab espera para ids de proyecto y rutas).
    pub fn url(base: &Url, segments: &[&str]) -> Url {
        let mut u = base.clone();
        {
            let mut ps = u.path_segments_mut().expect("URL base con path");
            ps.pop_if_empty();
            for s in segments {
                ps.push(s);
            }
        }
        u
    }
}

fn non_empty(v: &Option<String>) -> Option<String> {
    v.as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}

/// Errores de la integración. Los mensajes no incluyen secretos ni respuestas del proveedor.
#[derive(Debug, thiserror::Error)]
pub enum GitError {
    #[error("no tienes una cuenta de {0} conectada")]
    NotLinked(&'static str),
    #[error("la conexión con {0} expiró o fue revocada; vuelve a conectarla")]
    TokenRejected(&'static str),
    #[error("{0} no está configurado en el servidor")]
    NotConfigured(&'static str),
    #[error("no encontrado en el repositorio o sin acceso")]
    NotFound,
    #[error("el proveedor denegó el acceso")]
    Forbidden,
    #[error("el archivo cambió en el repositorio; sincroniza antes de volver a intentar")]
    Conflict,
    #[error("el archivo es demasiado grande")]
    TooLarge,
    #[error("{0}")]
    Invalid(String),
    #[error("error al comunicarse con el proveedor")]
    Upstream(#[from] anyhow::Error),
}

impl From<GitError> for AppError {
    fn from(e: GitError) -> Self {
        match e {
            GitError::Conflict => AppError::Conflict(e.to_string()),
            GitError::Upstream(err) => AppError::Internal(err),
            other => AppError::BadRequest(other.to_string()),
        }
    }
}

impl From<sqlx::Error> for GitError {
    fn from(e: sqlx::Error) -> Self {
        GitError::Upstream(e.into())
    }
}

/// Cliente HTTP para los proveedores: timeout corto y redirecciones solo dentro del mismo host
/// (reqwest además quita `Authorization` si cambiara de host).
pub fn http() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(concat!("kimeku/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(20))
            .connect_timeout(std::time::Duration::from_secs(10))
            .redirect(reqwest::redirect::Policy::custom(|attempt| {
                let same_host = attempt
                    .previous()
                    .first()
                    .map(|first| {
                        first.host_str() == attempt.url().host_str()
                            && first.port_or_known_default()
                                == attempt.url().port_or_known_default()
                            && first.scheme() == attempt.url().scheme()
                    })
                    .unwrap_or(false);
                if same_host && attempt.previous().len() < 5 {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .expect("cliente HTTP")
    })
}

// ───────────────────────── Validación ─────────────────────────

pub const MAX_REPO_LEN: usize = 255;
pub const MAX_BRANCH_LEN: usize = 255;
pub const MAX_PATH_LEN: usize = 1024;

fn valid_name_segment(s: &str) -> bool {
    !s.is_empty()
        && s != "."
        && s != ".."
        && s.len() <= 100
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// `owner/repo` (GitHub) o `grupo/subgrupo/proyecto` (GitLab).
pub fn validate_repo_full_name(kind: ProviderKind, name: &str) -> Result<(), GitError> {
    let err =
        || GitError::Invalid("nombre de repositorio no válido (formato: dueño/repositorio)".into());
    if name.is_empty() || name.len() > MAX_REPO_LEN {
        return Err(err());
    }
    let segs: Vec<&str> = name.split('/').collect();
    let count_ok = match kind {
        ProviderKind::Github => segs.len() == 2,
        ProviderKind::Gitlab => (2..=20).contains(&segs.len()),
    };
    if !count_ok || !segs.iter().all(|s| valid_name_segment(s)) {
        return Err(err());
    }
    Ok(())
}

/// Rama: caracteres seguros, sin `..`, sin `/` inicial/final, sin `//`, sin `-` inicial.
pub fn validate_branch(branch: &str) -> Result<(), GitError> {
    let ok = !branch.is_empty()
        && branch.len() <= MAX_BRANCH_LEN
        && !branch.starts_with(['/', '-', '.'])
        && !branch.ends_with(['/', '.'])
        && !branch.contains("..")
        && !branch.contains("//")
        && !branch.ends_with(".lock")
        && branch
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/'));
    if ok {
        Ok(())
    } else {
        Err(GitError::Invalid("nombre de rama no válido".into()))
    }
}

/// Ruta relativa dentro del repo. `allow_empty` para `basePath`.
/// Rechaza rutas absolutas, `.`/`..`, `\`, segmentos vacíos y caracteres de control.
/// Devuelve la ruta normalizada (sin `/` final).
pub fn normalize_repo_path(path: &str, allow_empty: bool) -> Result<String, GitError> {
    let err = || {
        GitError::Invalid(
            "ruta no válida: debe ser relativa a la raíz del repositorio, sin '..' ni '/' inicial"
                .into(),
        )
    };
    if path.len() > MAX_PATH_LEN {
        return Err(err());
    }
    if path.starts_with('/') || path.contains('\\') || path.chars().any(|c| c.is_control()) {
        return Err(err());
    }
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if allow_empty {
            Ok(String::new())
        } else {
            Err(err())
        };
    }
    for seg in trimmed.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." || seg.trim() != seg {
            return Err(err());
        }
    }
    Ok(trimmed.to_string())
}

/// `basePath/path`, ambos validados.
pub fn join_repo_path(base: &str, path: &str) -> Result<String, GitError> {
    let base = normalize_repo_path(base, true)?;
    let path = normalize_repo_path(path, false)?;
    let full = if base.is_empty() {
        path
    } else {
        format!("{base}/{path}")
    };
    if full.len() > MAX_PATH_LEN {
        return Err(GitError::Invalid("ruta demasiado larga".into()));
    }
    Ok(full)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repo_names() {
        assert!(validate_repo_full_name(ProviderKind::Github, "devitz/kimeku").is_ok());
        assert!(validate_repo_full_name(ProviderKind::Github, "a/b/c").is_err());
        assert!(validate_repo_full_name(ProviderKind::Github, "../b").is_err());
        assert!(validate_repo_full_name(ProviderKind::Github, "a/..").is_err());
        assert!(validate_repo_full_name(ProviderKind::Github, "a/b?x=1").is_err());
        assert!(validate_repo_full_name(ProviderKind::Gitlab, "g/sub/p").is_ok());
        assert!(validate_repo_full_name(ProviderKind::Gitlab, "p").is_err());
    }

    #[test]
    fn branches() {
        assert!(validate_branch("main").is_ok());
        assert!(validate_branch("feature/x-1").is_ok());
        assert!(validate_branch("../x").is_err());
        assert!(validate_branch("a..b").is_err());
        assert!(validate_branch("-x").is_err());
        assert!(validate_branch("a b").is_err());
        assert!(validate_branch("").is_err());
    }

    #[test]
    fn paths() {
        assert_eq!(normalize_repo_path("src/", true).unwrap(), "src");
        assert_eq!(normalize_repo_path("", true).unwrap(), "");
        assert!(normalize_repo_path("", false).is_err());
        assert!(normalize_repo_path("/etc", true).is_err());
        assert!(normalize_repo_path("../x", true).is_err());
        assert!(normalize_repo_path("a/../../x", true).is_err());
        assert!(normalize_repo_path("a//b", true).is_err());
        assert!(normalize_repo_path("a\\b", true).is_err());
        assert!(normalize_repo_path("a/./b", true).is_err());
        assert_eq!(join_repo_path("src", "lib/a.rs").unwrap(), "src/lib/a.rs");
        assert_eq!(join_repo_path("", "a.rs").unwrap(), "a.rs");
        assert!(join_repo_path("src", "../a.rs").is_err());
    }

    #[test]
    fn url_encodes_segments() {
        let base = Url::parse("https://gitlab.com/api/v4").unwrap();
        let u = Endpoints::url(
            &base,
            &["projects", "g/p", "repository", "files", "a/b c.rs"],
        );
        assert_eq!(
            u.as_str(),
            "https://gitlab.com/api/v4/projects/g%2Fp/repository/files/a%2Fb%20c.rs"
        );
    }
}
