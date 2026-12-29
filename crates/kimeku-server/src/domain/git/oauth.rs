//! Vinculación de cuentas GitHub/GitLab (acceso a repositorios, NO login).
//!
//! **Estado OAuth**: se guarda del lado del servidor en una cookie de vida corta
//! (`kimeku_oauth_link`, 10 min, HttpOnly, SameSite=Lax, `Path=/api/integrations`,
//! `Secure` en https) cuyo valor está **cifrado y autenticado** con el llavero
//! (AES-256-GCM, `enc:v2:...`). Contiene proveedor, `state` aleatorio, verificador PKCE,
//! id del usuario y expiración. El navegador no puede leerla ni alterarla, y el callback
//! exige que coincidan `state` (comparación en tiempo constante), proveedor y usuario.
//! La cookie se borra en el callback (éxito o error), así que cada `state` es de un solo uso.
//!
//! **PKCE**: S256 (GitHub y GitLab lo soportan). El verificador nunca sale del servidor
//! salvo en el intercambio del código.
//!
//! **Tokens**: solo se guardan cifrados (`oauth_accounts.access_token_enc` /
//! `refresh_token_enc`), nunca se registran ni se devuelven. Si un token de acceso
//! expira y hay refresh token (GitLab; GitHub con tokens que expiran) se renueva
//! bajo `SELECT ... FOR UPDATE` para que dos peticiones no consuman el mismo refresh token.

use anyhow::anyhow;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::client::json_body;
use super::{Endpoints, GitError, ProviderKind, http};
use crate::AppState;
use crate::domain::flows::store::finish_tx;
use kimeku_core::crypto::{SecretFormat, ct_eq, generate_secret, sha256};

pub const STATE_COOKIE: &str = "kimeku_oauth_link";
pub const STATE_COOKIE_PATH: &str = "/api/integrations";
pub const STATE_TTL_SECS: i64 = 600;

/// Contenido (cifrado) de la cookie de estado.
#[derive(Serialize, Deserialize)]
struct LinkState {
    /// proveedor
    p: String,
    /// state
    s: String,
    /// verificador PKCE
    v: String,
    /// usuario
    u: String,
    /// expiración (unix)
    e: i64,
}

/// Inicio del flujo: URL de autorización + valor de la cookie de estado.
pub struct AuthorizeStart {
    pub url: url::Url,
    pub cookie_value: String,
}

pub fn redirect_uri(state: &AppState, kind: ProviderKind) -> String {
    format!(
        "{}/api/integrations/{}/callback",
        state.config.public_url.trim_end_matches('/'),
        kind.as_str()
    )
}

fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(sha256(verifier.as_bytes()))
}

pub fn start(state: &AppState, ep: &Endpoints, user_id: &str) -> Result<AuthorizeStart, GitError> {
    let client_id = ep
        .client_id
        .as_deref()
        .filter(|_| ep.is_configured())
        .ok_or(GitError::NotConfigured(ep.kind.label()))?;
    let st = generate_secret(43, SecretFormat::Base64Url);
    let verifier = generate_secret(64, SecretFormat::Base64Url);
    let payload = LinkState {
        p: ep.kind.as_str().into(),
        s: st.clone(),
        v: verifier.clone(),
        u: user_id.into(),
        e: jiff::Timestamp::now().as_second() + STATE_TTL_SECS,
    };
    let json =
        Zeroizing::new(serde_json::to_string(&payload).map_err(|e| GitError::Upstream(e.into()))?);
    let cookie_value = state
        .keyring
        .encrypt(&json)
        .map_err(|e| GitError::Upstream(anyhow!("cifrar estado: {e}")))?;

    let path: &[&str] = match ep.kind {
        ProviderKind::Github => &["login", "oauth", "authorize"],
        ProviderKind::Gitlab => &["oauth", "authorize"],
    };
    let mut url = Endpoints::url(&ep.web, path);
    url.query_pairs_mut()
        .append_pair("client_id", client_id)
        .append_pair("redirect_uri", &redirect_uri(state, ep.kind))
        .append_pair("response_type", "code")
        .append_pair("scope", ep.kind.oauth_scope())
        .append_pair("state", &st)
        .append_pair("code_challenge", &pkce_challenge(&verifier))
        .append_pair("code_challenge_method", "S256");
    if ep.kind == ProviderKind::Github {
        url.query_pairs_mut().append_pair("allow_signup", "false");
    }
    Ok(AuthorizeStart { url, cookie_value })
}

/// Valida la cookie de estado contra el `state` recibido, el proveedor y el usuario actual.
/// Devuelve el verificador PKCE.
pub fn verify_state(
    state: &AppState,
    cookie_value: Option<&str>,
    kind: ProviderKind,
    received_state: &str,
    user_id: &str,
) -> Option<Zeroizing<String>> {
    let raw = cookie_value?;
    if raw.len() > 4096 {
        return None;
    }
    let json = state.keyring.decrypt(raw).ok()?;
    let ls: LinkState = serde_json::from_str(&json).ok()?;
    let ok = ls.p == kind.as_str()
        && ls.u == user_id
        && ls.e >= jiff::Timestamp::now().as_second()
        && !received_state.is_empty()
        && ct_eq(ls.s.as_bytes(), received_state.as_bytes());
    ok.then(|| Zeroizing::new(ls.v))
}

/// Tokens devueltos por el proveedor.
pub struct TokenSet {
    pub access: Zeroizing<String>,
    pub refresh: Option<Zeroizing<String>>,
    pub expires_in: Option<i64>,
    pub scope: Option<String>,
}

#[derive(Deserialize)]
struct TokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    scope: Option<String>,
    error: Option<String>,
}

fn token_url(ep: &Endpoints) -> url::Url {
    match ep.kind {
        ProviderKind::Github => Endpoints::url(&ep.web, &["login", "oauth", "access_token"]),
        ProviderKind::Gitlab => Endpoints::url(&ep.web, &["oauth", "token"]),
    }
}

async fn token_request(ep: &Endpoints, params: &[(&str, &str)]) -> Result<TokenSet, GitError> {
    let (Some(id), Some(secret)) = (ep.client_id.as_deref(), ep.client_secret.as_deref()) else {
        return Err(GitError::NotConfigured(ep.kind.label()));
    };
    let body = {
        let mut ser = url::form_urlencoded::Serializer::new(String::new());
        ser.append_pair("client_id", id)
            .append_pair("client_secret", secret);
        for (k, v) in params {
            ser.append_pair(k, v);
        }
        Zeroizing::new(ser.finish())
    };
    let resp = http()
        .post(token_url(ep))
        .header("Accept", "application/json")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(body.as_str().to_owned())
        .send()
        .await
        .map_err(|e| {
            GitError::Upstream(anyhow!("token {}: {}", ep.kind.label(), e.without_url()))
        })?;
    let status = resp.status();
    if status == StatusCode::BAD_REQUEST || status == StatusCode::UNAUTHORIZED {
        return Err(GitError::TokenRejected(ep.kind.label()));
    }
    if !status.is_success() {
        return Err(GitError::Upstream(anyhow!(
            "token {} respondió {}",
            ep.kind.label(),
            status.as_u16()
        )));
    }
    let t: TokenResponse = json_body(resp).await?;
    if t.error.is_some() {
        return Err(GitError::TokenRejected(ep.kind.label()));
    }
    let access = t
        .access_token
        .filter(|s| !s.is_empty())
        .ok_or_else(|| GitError::Upstream(anyhow!("respuesta de token sin access_token")))?;
    Ok(TokenSet {
        access: Zeroizing::new(access),
        refresh: t
            .refresh_token
            .filter(|s| !s.is_empty())
            .map(Zeroizing::new),
        expires_in: t.expires_in.filter(|s| *s > 0),
        scope: t.scope,
    })
}

/// Intercambia el código de autorización (con el verificador PKCE).
pub async fn exchange_code(
    state: &AppState,
    ep: &Endpoints,
    code: &str,
    verifier: &str,
) -> Result<TokenSet, GitError> {
    token_request(
        ep,
        &[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", &redirect_uri(state, ep.kind)),
            ("code_verifier", verifier),
        ],
    )
    .await
}

/// Resultado de guardar la vinculación.
pub enum LinkOutcome {
    Linked,
    /// La cuenta del proveedor ya está vinculada a otro usuario de Kimeku.
    LinkedToOtherUser,
}

/// Guarda (cifrados) los tokens de la cuenta `account_id` para `user_id`.
/// Un usuario tiene como máximo una cuenta vinculada por proveedor.
pub async fn store_link(
    state: &AppState,
    ep: &Endpoints,
    user_id: &str,
    account_id: &str,
    tokens: &TokenSet,
) -> Result<LinkOutcome, GitError> {
    let enc = |v: &str| {
        state
            .keyring
            .encrypt(v)
            .map_err(|e| GitError::Upstream(anyhow!("cifrar token: {e}")))
    };
    let access_enc = enc(&tokens.access)?;
    let refresh_enc = tokens.refresh.as_deref().map(|r| enc(r)).transpose()?;
    let base_url = match ep.kind {
        ProviderKind::Gitlab => Some(ep.web_base_str()),
        ProviderKind::Github => None,
    };
    let scope = tokens
        .scope
        .clone()
        .unwrap_or_else(|| ep.kind.oauth_scope().to_string());
    let scope: String = scope.chars().take(500).collect();

    let mut tx = state.pool.begin().await?;
    let r: Result<LinkOutcome, GitError> = async {
        let owner: Option<String> = sqlx::query_scalar(
            "SELECT user_id FROM oauth_accounts WHERE provider = $1 AND provider_account_id = $2 FOR UPDATE",
        )
        .bind(ep.kind.as_str())
        .bind(account_id)
        .fetch_optional(&mut *tx)
        .await?;
        if owner.as_deref().is_some_and(|o| o != user_id) {
            return Ok(LinkOutcome::LinkedToOtherUser);
        }
        sqlx::query("DELETE FROM oauth_accounts WHERE user_id = $1 AND provider = $2 AND provider_account_id <> $3")
            .bind(user_id)
            .bind(ep.kind.as_str())
            .bind(account_id)
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO oauth_accounts (user_id, provider, provider_account_id, provider_base_url,
                                         access_token_enc, refresh_token_enc, expires_at, scope)
             VALUES ($1, $2, $3, $4, $5, $6,
                     CASE WHEN $7::bigint IS NULL THEN NULL ELSE now() + make_interval(secs => $7::bigint) END, $8)
             ON CONFLICT (provider, provider_account_id) DO UPDATE SET
               provider_base_url = EXCLUDED.provider_base_url,
               access_token_enc = EXCLUDED.access_token_enc,
               refresh_token_enc = EXCLUDED.refresh_token_enc,
               expires_at = EXCLUDED.expires_at,
               scope = EXCLUDED.scope",
        )
        .bind(user_id)
        .bind(ep.kind.as_str())
        .bind(account_id)
        .bind(base_url)
        .bind(access_enc)
        .bind(refresh_enc)
        .bind(tokens.expires_in)
        .bind(scope)
        .execute(&mut *tx)
        .await?;
        Ok(LinkOutcome::Linked)
    }
    .await;
    finish_tx(tx, r).await
}

/// Token de acceso vigente del usuario para el proveedor (renovándolo si expiró).
pub async fn access_token(
    state: &AppState,
    ep: &Endpoints,
    user_id: &str,
) -> Result<Zeroizing<String>, GitError> {
    const SELECT: &str = "SELECT id, access_token_enc, refresh_token_enc,
                (expires_at IS NOT NULL AND expires_at < now() + interval '60 seconds') AS expired
           FROM oauth_accounts
          WHERE user_id = $1 AND provider = $2 AND access_token_enc IS NOT NULL
          ORDER BY updated_at DESC LIMIT 1";
    let row: Option<(String, String, Option<String>, bool)> = sqlx::query_as(SELECT)
        .bind(user_id)
        .bind(ep.kind.as_str())
        .fetch_optional(&state.pool)
        .await?;
    let Some((_, access_enc, _, expired)) = row else {
        return Err(GitError::NotLinked(ep.kind.label()));
    };
    let decrypt = |v: &str| {
        state
            .keyring
            .decrypt(v)
            .map_err(|_| GitError::TokenRejected(ep.kind.label()))
    };
    if !expired {
        return decrypt(&access_enc);
    }

    // Renovar con bloqueo de fila.
    let mut tx = state.pool.begin().await?;
    let r: Result<Zeroizing<String>, GitError> = async {
        let row: Option<(String, String, Option<String>, bool)> =
            sqlx::query_as(sqlx::AssertSqlSafe(format!("{SELECT} FOR UPDATE")))
                .bind(user_id)
                .bind(ep.kind.as_str())
                .fetch_optional(&mut *tx)
                .await?;
        let Some((id, access_enc, refresh_enc, expired)) = row else {
            return Err(GitError::NotLinked(ep.kind.label()));
        };
        if !expired {
            return decrypt(&access_enc);
        }
        let Some(refresh_enc) = refresh_enc else {
            return Err(GitError::TokenRejected(ep.kind.label()));
        };
        let refresh = decrypt(&refresh_enc)?;
        let redirect = redirect_uri(state, ep.kind);
        let tokens = token_request(
            ep,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", &refresh),
                ("redirect_uri", &redirect),
            ],
        )
        .await?;
        let enc = |v: &str| {
            state
                .keyring
                .encrypt(v)
                .map_err(|e| GitError::Upstream(anyhow!("cifrar token: {e}")))
        };
        let new_access = enc(&tokens.access)?;
        let new_refresh = tokens.refresh.as_deref().map(|r| enc(r)).transpose()?;
        sqlx::query(
            "UPDATE oauth_accounts SET access_token_enc = $2,
                    refresh_token_enc = COALESCE($3, refresh_token_enc),
                    expires_at = CASE WHEN $4::bigint IS NULL THEN NULL ELSE now() + make_interval(secs => $4::bigint) END
              WHERE id = $1",
        )
        .bind(&id)
        .bind(new_access)
        .bind(new_refresh)
        .bind(tokens.expires_in)
        .execute(&mut *tx)
        .await?;
        Ok(tokens.access)
    }
    .await;
    finish_tx(tx, r).await
}

/// Revoca el token en el proveedor (mejor esfuerzo; los errores solo se registran).
pub async fn revoke_token(ep: &Endpoints, token: &str) {
    let (Some(id), Some(secret)) = (ep.client_id.as_deref(), ep.client_secret.as_deref()) else {
        return;
    };
    let result = match ep.kind {
        ProviderKind::Github => {
            http()
                .delete(Endpoints::url(&ep.api, &["applications", id, "token"]))
                .basic_auth(id, Some(secret))
                .header("Accept", "application/vnd.github+json")
                .json(&serde_json::json!({ "access_token": token }))
                .send()
                .await
        }
        ProviderKind::Gitlab => {
            let body = Zeroizing::new(
                url::form_urlencoded::Serializer::new(String::new())
                    .append_pair("client_id", id)
                    .append_pair("client_secret", secret)
                    .append_pair("token", token)
                    .finish(),
            );
            http()
                .post(Endpoints::url(&ep.web, &["oauth", "revoke"]))
                .header("Content-Type", "application/x-www-form-urlencoded")
                .body(body.as_str().to_owned())
                .send()
                .await
        }
    };
    match result {
        Ok(r) if r.status().is_success() || r.status() == StatusCode::NOT_FOUND => {}
        Ok(r) => tracing::warn!(
            provider = ep.kind.as_str(),
            status = r.status().as_u16(),
            "no se pudo revocar el token"
        ),
        Err(e) => {
            tracing::warn!(provider = ep.kind.as_str(), error = %e.without_url(), "no se pudo revocar el token")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_s256_is_base64url_sha256() {
        // Valor de referencia calculado con:
        // printf '<verificador>' | openssl dgst -sha256 -binary | base64 | tr '+/' '-_' | tr -d '='
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mJ0vtqvSIDQdKfnTzjvKimvtsrnUEQ"),
            "pAwnjcL6DfW4zijGarB45UGV9aEyyzB4LkeZ4TSsoOY"
        );
    }
}
