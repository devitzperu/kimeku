//! Webhooks entrantes de push: verificación de firmas y lectura del payload.

use hmac::{Hmac, KeyInit, Mac};
use serde::Deserialize;
use sha2::Sha256;

use super::ProviderKind;
use kimeku_core::crypto::ct_eq;

/// Tamaño máximo del cuerpo de un webhook.
pub const MAX_BODY: usize = 5 * 1024 * 1024;

/// GitHub: `X-Hub-Signature-256: sha256=<hex(HMAC-SHA256(secret, raw_body))>`.
/// Comparación en tiempo constante sobre los bytes del MAC (no sobre el hex).
pub fn verify_github_signature(secret: &[u8], body: &[u8], header: Option<&str>) -> bool {
    let Some(sig_hex) = header.and_then(|h| h.trim().strip_prefix("sha256=")) else {
        return false;
    };
    let Ok(sig) = hex::decode(sig_hex) else {
        return false;
    };
    let Ok(mut mac) = Hmac::<Sha256>::new_from_slice(secret) else {
        return false;
    };
    mac.update(body);
    let expected = mac.finalize().into_bytes();
    ct_eq(&expected, &sig)
}

/// GitLab: `X-Gitlab-Token: <secreto>` (comparación en tiempo constante).
pub fn verify_gitlab_token(secret: &[u8], header: Option<&str>) -> bool {
    match header {
        Some(h) => ct_eq(h.as_bytes(), secret),
        None => false,
    }
}

/// Firma GitHub para tests y clientes (`sha256=...`).
pub fn github_signature(secret: &[u8], body: &[u8]) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(secret).expect("HMAC acepta cualquier longitud");
    mac.update(body);
    format!("sha256={}", hex::encode(mac.finalize().into_bytes()))
}

/// Datos mínimos de un evento de push.
#[derive(Debug, Clone)]
pub struct PushEvent {
    pub repo_full_name: String,
    /// `refs/heads/<rama>`
    pub git_ref: String,
    /// Commit HEAD después del push (`after`).
    pub after: Option<String>,
}

impl PushEvent {
    /// Rama del push (`None` si es un tag u otra ref).
    pub fn branch(&self) -> Option<&str> {
        self.git_ref.strip_prefix("refs/heads/")
    }

    /// ¿El push borró la rama? (`after` = 000…)
    pub fn is_deletion(&self) -> bool {
        self.after
            .as_deref()
            .is_some_and(|a| !a.is_empty() && a.chars().all(|c| c == '0'))
    }
}

#[derive(Deserialize)]
struct GhRepo {
    full_name: String,
}
#[derive(Deserialize)]
struct GhPush {
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    after: Option<String>,
    repository: Option<GhRepo>,
}

#[derive(Deserialize)]
struct GlProject {
    path_with_namespace: String,
}
#[derive(Deserialize)]
struct GlPush {
    object_kind: Option<String>,
    #[serde(rename = "ref")]
    git_ref: Option<String>,
    after: Option<String>,
    project: Option<GlProject>,
}

/// Nombre del repositorio del payload (para buscar bindings candidatos antes de verificar).
pub fn repo_full_name(kind: ProviderKind, body: &[u8]) -> Option<String> {
    let name = match kind {
        ProviderKind::Github => {
            #[derive(Deserialize)]
            struct P {
                repository: Option<GhRepo>,
            }
            serde_json::from_slice::<P>(body)
                .ok()?
                .repository?
                .full_name
        }
        ProviderKind::Gitlab => {
            #[derive(Deserialize)]
            struct P {
                project: Option<GlProject>,
            }
            serde_json::from_slice::<P>(body)
                .ok()?
                .project?
                .path_with_namespace
        }
    };
    (!name.is_empty() && name.len() <= super::MAX_REPO_LEN).then_some(name)
}

/// Lee un push. `None` si el evento no es un push (o no se puede leer).
pub fn parse_push(
    kind: ProviderKind,
    event_header: Option<&str>,
    body: &[u8],
) -> Option<PushEvent> {
    match kind {
        ProviderKind::Github => {
            if event_header != Some("push") {
                return None;
            }
            let p: GhPush = serde_json::from_slice(body).ok()?;
            Some(PushEvent {
                repo_full_name: p.repository?.full_name,
                git_ref: p.git_ref?,
                after: p.after,
            })
        }
        ProviderKind::Gitlab => {
            let p: GlPush = serde_json::from_slice(body).ok()?;
            let is_push =
                event_header == Some("Push Hook") || p.object_kind.as_deref() == Some("push");
            if !is_push || p.object_kind.as_deref().is_some_and(|k| k != "push") {
                return None;
            }
            Some(PushEvent {
                repo_full_name: p.project?.path_with_namespace,
                git_ref: p.git_ref?,
                after: p.after,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_signature_roundtrip() {
        let sig = github_signature(b"secreto", b"{}");
        assert!(verify_github_signature(b"secreto", b"{}", Some(&sig)));
        assert!(!verify_github_signature(b"otro", b"{}", Some(&sig)));
        assert!(!verify_github_signature(b"secreto", b"{ }", Some(&sig)));
        assert!(!verify_github_signature(b"secreto", b"{}", None));
        assert!(!verify_github_signature(
            b"secreto",
            b"{}",
            Some("sha1=abc")
        ));
        assert!(!verify_github_signature(
            b"secreto",
            b"{}",
            Some("sha256=zz")
        ));
    }

    #[test]
    fn gitlab_token() {
        assert!(verify_gitlab_token(b"abc", Some("abc")));
        assert!(!verify_gitlab_token(b"abc", Some("abd")));
        assert!(!verify_gitlab_token(b"abc", None));
    }

    #[test]
    fn parse_events() {
        let body = br#"{"ref":"refs/heads/main","after":"abc","repository":{"full_name":"o/r"}}"#;
        let e = parse_push(ProviderKind::Github, Some("push"), body).unwrap();
        assert_eq!(e.branch(), Some("main"));
        assert!(parse_push(ProviderKind::Github, Some("issues"), body).is_none());
        let gl = br#"{"object_kind":"push","ref":"refs/heads/dev","after":"0000000000","project":{"path_with_namespace":"g/p"}}"#;
        let e = parse_push(ProviderKind::Gitlab, Some("Push Hook"), gl).unwrap();
        assert!(e.is_deletion());
        assert_eq!(
            repo_full_name(ProviderKind::Gitlab, gl).as_deref(),
            Some("g/p")
        );
    }
}
