//! Integraciones GitHub/GitLab con un proveedor simulado (servidor HTTP local).
//! Requiere KIMEKU_TEST_DATABASE_URL (si no está, los tests se omiten).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::Json;
use axum::Router;
use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, Request, StatusCode, header};
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use base64::Engine;
use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use kimeku_server::domain::git::webhook::github_signature;
use kimeku_server::test_support::{self, TestCtx, TestUser};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

const GH_TOKEN: &str = "gho_token_en_claro_123";
const GL_OLD_TOKEN: &str = "glpat_viejo";
const GL_NEW_TOKEN: &str = "glpat_nuevo";
const REPO: &str = "acme/app";

// ───────────────────────── Proveedor simulado ─────────────────────────

#[derive(Default)]
struct Mock {
    /// (rama, ruta) → (contenido, sha, commit)
    files: HashMap<(String, String), (String, String, String)>,
    token_requests: Vec<HashMap<String, String>>,
    requested_paths: Vec<String>,
    hooks: Vec<Value>,
    deleted_hooks: Vec<String>,
    writes: Vec<Value>,
    gitlab_file_tokens: Vec<String>,
}

type Shared = Arc<Mutex<Mock>>;

fn bearer_ok(h: &HeaderMap, token: &str) -> bool {
    h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) == Some(&format!("Bearer {token}"))
}

fn parse_form(body: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(body.as_bytes())
        .into_owned()
        .collect()
}

async fn gh_token(State(m): State<Shared>, body: String) -> impl IntoResponse {
    let form = parse_form(&body);
    let ok = form.get("code").map(String::as_str) == Some("good-code")
        && form.contains_key("code_verifier")
        && form.get("client_secret").map(String::as_str) == Some("gh-secret");
    m.lock().unwrap().token_requests.push(form);
    if ok {
        Json(json!({"access_token": GH_TOKEN, "scope": "repo", "token_type": "bearer"}))
    } else {
        Json(json!({"error": "bad_verification_code"}))
    }
}

async fn gh_user(h: HeaderMap) -> impl IntoResponse {
    if !bearer_ok(&h, GH_TOKEN) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    Json(json!({"id": 4242, "login": "octo"})).into_response()
}

async fn gh_repo(h: HeaderMap, Path((o, r)): Path<(String, String)>) -> impl IntoResponse {
    if !bearer_ok(&h, GH_TOKEN) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    if format!("{o}/{r}").eq_ignore_ascii_case(REPO) {
        Json(json!({"full_name": REPO, "default_branch": "main"})).into_response()
    } else {
        StatusCode::NOT_FOUND.into_response()
    }
}

async fn gh_get_contents(
    State(m): State<Shared>,
    h: HeaderMap,
    Path((_o, _r, path)): Path<(String, String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    if !bearer_ok(&h, GH_TOKEN) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut m = m.lock().unwrap();
    m.requested_paths.push(path.clone());
    let branch = q.get("ref").cloned().unwrap_or_default();
    match m.files.get(&(branch, path)) {
        Some((content, sha, _)) => Json(json!({
            "type": "file", "encoding": "base64", "size": content.len(),
            "content": STANDARD.encode(content), "sha": sha,
        }))
        .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn gh_put_contents(
    State(m): State<Shared>,
    h: HeaderMap,
    Path((_o, _r, path)): Path<(String, String, String)>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !bearer_ok(&h, GH_TOKEN) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    let mut m = m.lock().unwrap();
    m.writes.push(body.clone());
    let branch = body["branch"].as_str().unwrap_or("").to_string();
    let key = (branch, path);
    let current_sha = m.files.get(&key).map(|f| f.1.clone());
    if current_sha.as_deref() != body["sha"].as_str() {
        return (
            StatusCode::CONFLICT,
            Json(json!({"message": "sha mismatch"})),
        )
            .into_response();
    }
    let content =
        String::from_utf8(STANDARD.decode(body["content"].as_str().unwrap()).unwrap()).unwrap();
    let new_sha = format!("blob-{}", m.writes.len());
    let commit = format!("{:040x}", m.writes.len() + 1000);
    m.files
        .insert(key, (content, new_sha.clone(), commit.clone()));
    Json(json!({"content": {"sha": new_sha}, "commit": {"sha": commit}})).into_response()
}

async fn gh_commits(
    State(m): State<Shared>,
    Path((_o, _r)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let m = m.lock().unwrap();
    let key = (
        q.get("sha").cloned().unwrap_or_default(),
        q.get("path").cloned().unwrap_or_default(),
    );
    match m.files.get(&key) {
        Some((_, _, commit)) => Json(json!([{ "sha": commit }])),
        None => Json(json!([])),
    }
}

async fn gh_create_hook(
    State(m): State<Shared>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !bearer_ok(&h, GH_TOKEN) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    m.lock().unwrap().hooks.push(body);
    (StatusCode::CREATED, Json(json!({"id": 77}))).into_response()
}

async fn gh_delete_hook(
    State(m): State<Shared>,
    Path((_o, _r, id)): Path<(String, String, String)>,
) -> StatusCode {
    m.lock().unwrap().deleted_hooks.push(id);
    StatusCode::NO_CONTENT
}

async fn gl_token(State(m): State<Shared>, body: String) -> impl IntoResponse {
    let form = parse_form(&body);
    let ok = form.get("grant_type").map(String::as_str) == Some("refresh_token")
        && form.get("refresh_token").map(String::as_str) == Some("gl-refresh-1");
    m.lock().unwrap().token_requests.push(form);
    if ok {
        Json(json!({"access_token": GL_NEW_TOKEN, "refresh_token": "gl-refresh-2", "expires_in": 7200})).into_response()
    } else {
        (
            StatusCode::BAD_REQUEST,
            Json(json!({"error": "invalid_grant"})),
        )
            .into_response()
    }
}

async fn gl_file(
    State(m): State<Shared>,
    h: HeaderMap,
    Path((project, path)): Path<(String, String)>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let auth = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_string();
    let mut m = m.lock().unwrap();
    m.gitlab_file_tokens.push(auth.clone());
    if auth != format!("Bearer {GL_NEW_TOKEN}") {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    assert_eq!(project, "grupo/sub/proyecto");
    let branch = q.get("ref").cloned().unwrap_or_default();
    match m.files.get(&(branch, path)) {
        Some((content, sha, commit)) => Json(json!({
            "content": STANDARD.encode(content), "encoding": "base64",
            "blob_id": sha, "last_commit_id": commit, "size": content.len(),
        }))
        .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn start_mock() -> (String, Shared) {
    let shared: Shared = Arc::default();
    let app = Router::new()
        .route("/login/oauth/access_token", post(gh_token))
        .route("/api/user", get(gh_user))
        .route("/api/repos/{o}/{r}", get(gh_repo))
        .route("/api/repos/{o}/{r}/commits", get(gh_commits))
        .route(
            "/api/repos/{o}/{r}/contents/{*path}",
            get(gh_get_contents).put(gh_put_contents),
        )
        .route("/api/repos/{o}/{r}/hooks", post(gh_create_hook))
        .route(
            "/api/repos/{o}/{r}/hooks/{id}",
            axum::routing::delete(gh_delete_hook),
        )
        .route("/gitlab/oauth/token", post(gl_token))
        .route(
            "/gitlab/api/v4/projects/{project}/repository/files/{path}",
            get(gl_file),
        )
        .route("/unused", put(|| async { StatusCode::OK }))
        .with_state(shared.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), shared)
}

// ───────────────────────── Contexto ─────────────────────────

struct Env {
    ctx: TestCtx,
    mock: Shared,
}

async fn setup_with(public_url: &str) -> Option<Env> {
    let mut ctx = test_support::setup().await?;
    let (base, mock) = start_mock().await;
    let mut cfg = (*ctx.state.config).clone();
    cfg.public_url = public_url.into();
    cfg.github_base_url = Some(base.clone());
    cfg.github_api_url = Some(format!("{base}/api"));
    cfg.github_client_id = Some("gh-client".into());
    cfg.github_client_secret = Some("gh-secret".into());
    cfg.gitlab_base_url = Some(format!("{base}/gitlab"));
    cfg.gitlab_client_id = Some("gl-client".into());
    cfg.gitlab_client_secret = Some("gl-secret".into());
    let mut state = ctx.state.clone();
    state.config = Arc::new(cfg);
    ctx.app = kimeku_server::app(state.clone());
    ctx.state = state;
    Some(Env { ctx, mock })
}

async fn setup() -> Option<Env> {
    let env = setup_with("http://localhost:3000").await;
    if env.is_none() {
        eprintln!("KIMEKU_TEST_DATABASE_URL no definida: test omitido");
    }
    env
}

impl Env {
    async fn process(&self, owner: &TestUser) -> String {
        sqlx::query_scalar("INSERT INTO processes (org_id, title, created_by) VALUES ($1, 'Proceso', $2) RETURNING id")
            .bind(&self.ctx.org_id)
            .bind(&owner.id)
            .fetch_one(&self.ctx.state.pool)
            .await
            .unwrap()
    }

    async fn block(
        &self,
        process_id: &str,
        path: &str,
        code: &str,
        last_sha: Option<&str>,
    ) -> String {
        sqlx::query_scalar(
            "INSERT INTO process_code_blocks (process_id, language, path, cached_code, last_sha)
             VALUES ($1, 'rust', $2, $3, $4) RETURNING id",
        )
        .bind(process_id)
        .bind(path)
        .bind(code)
        .bind(last_sha)
        .fetch_one(&self.ctx.state.pool)
        .await
        .unwrap()
    }

    async fn link_github(&self, user: &TestUser) {
        let enc = self.ctx.state.keyring.encrypt(GH_TOKEN).unwrap();
        sqlx::query(
            "INSERT INTO oauth_accounts (user_id, provider, provider_account_id, access_token_enc)
             VALUES ($1, 'github', $2, $3)",
        )
        .bind(&user.id)
        .bind(format!("gh-{}", user.id))
        .bind(enc)
        .execute(&self.ctx.state.pool)
        .await
        .unwrap();
    }

    /// Binding GitHub con webhook activo y secreto conocido.
    async fn bind_with_secret(
        &self,
        process_id: &str,
        provider: &str,
        repo: &str,
        owner: &TestUser,
        secret: &str,
    ) {
        let enc = self.ctx.state.keyring.encrypt(secret).unwrap();
        sqlx::query(
            "INSERT INTO repo_bindings (process_id, provider, repo_full_name, default_branch, base_path,
                                        webhook_id, webhook_secret_enc, webhook_active, created_by)
             VALUES ($1, $2, $3, 'main', 'src', '77', $4, true, $5)",
        )
        .bind(process_id)
        .bind(provider)
        .bind(repo)
        .bind(enc)
        .bind(&owner.id)
        .execute(&self.ctx.state.pool)
        .await
        .unwrap();
    }

    fn put_file(&self, branch: &str, path: &str, content: &str, sha: &str, commit: &str) {
        self.mock.lock().unwrap().files.insert(
            (branch.into(), path.into()),
            (content.into(), sha.into(), commit.into()),
        );
    }

    async fn webhook(&self, provider: &str, headers: &[(&str, String)], body: &str) -> StatusCode {
        let mut b = Request::builder()
            .method("POST")
            .uri(format!("/api/integrations/webhooks/{provider}"))
            .header(header::CONTENT_TYPE, "application/json");
        for (k, v) in headers {
            b = b.header(*k, v);
        }
        self.ctx
            .raw(b.body(Body::from(body.to_string())).unwrap())
            .await
            .status()
    }

    async fn cached_code(&self, block_id: &str) -> String {
        sqlx::query_scalar("SELECT cached_code FROM process_code_blocks WHERE id = $1")
            .bind(block_id)
            .fetch_one(&self.ctx.state.pool)
            .await
            .unwrap()
    }

    async fn count(&self, sql: &str, id: &str) -> i64 {
        sqlx::query_scalar(sqlx::AssertSqlSafe(sql.to_string()))
            .bind(id)
            .fetch_one(&self.ctx.state.pool)
            .await
            .unwrap()
    }
}

fn push_body(branch: &str, after: &str) -> String {
    json!({
        "ref": format!("refs/heads/{branch}"),
        "after": after,
        "repository": { "full_name": REPO },
        "commits": [],
    })
    .to_string()
}

async fn get_raw(ctx: &TestCtx, uri: &str, cookies: &str) -> axum::response::Response {
    ctx.raw(
        Request::builder()
            .uri(uri)
            .header(header::COOKIE, cookies)
            .body(Body::empty())
            .unwrap(),
    )
    .await
}

fn location(resp: &axum::response::Response) -> String {
    resp.headers()
        .get(header::LOCATION)
        .expect("Location")
        .to_str()
        .unwrap()
        .to_string()
}

fn set_cookie_pair(resp: &axum::response::Response, name: &str) -> Option<String> {
    resp.headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with(&format!("{name}=")))
        .map(|v| v.split(';').next().unwrap().to_string())
}

fn query_param(url: &str, key: &str) -> Option<String> {
    url::Url::parse(url)
        .ok()?
        .query_pairs()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.into_owned())
}

// ───────────────────────── OAuth ─────────────────────────

#[tokio::test]
async fn oauth_callback_stores_encrypted_tokens_with_pkce() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let u = ctx.user("EDITOR", None).await;

    let resp = get_raw(ctx, "/api/integrations/github/connect", &u.cookie).await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let loc = location(&resp);
    assert!(loc.contains("/login/oauth/authorize"), "{loc}");
    assert_eq!(query_param(&loc, "scope").as_deref(), Some("repo"));
    assert_eq!(
        query_param(&loc, "code_challenge_method").as_deref(),
        Some("S256")
    );
    let state = query_param(&loc, "state").unwrap();
    let challenge = query_param(&loc, "code_challenge").unwrap();
    let cookie = set_cookie_pair(&resp, "kimeku_oauth_link").expect("cookie de estado");
    let raw_cookie = resp
        .headers()
        .get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .find(|v| v.starts_with("kimeku_oauth_link="))
        .unwrap();
    assert!(raw_cookie.contains("HttpOnly"), "{raw_cookie}");
    assert!(
        !cookie.contains(&state),
        "el state no viaja en claro en la cookie"
    );

    let resp = get_raw(
        ctx,
        &format!("/api/integrations/github/callback?code=good-code&state={state}"),
        &format!("{}; {cookie}", u.cookie),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::SEE_OTHER);
    let loc = location(&resp);
    assert!(
        loc.ends_with("/configuracion/integraciones?connected=github"),
        "{loc}"
    );

    // PKCE: el verificador enviado corresponde al challenge.
    let verifier = env.mock.lock().unwrap().token_requests[0]["code_verifier"].clone();
    assert_eq!(
        URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes())),
        challenge
    );

    let (account, enc): (String, String) = sqlx::query_as(
        "SELECT provider_account_id, access_token_enc FROM oauth_accounts WHERE user_id = $1 AND provider = 'github'",
    )
    .bind(&u.id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(account, "4242");
    assert!(enc.starts_with("enc:v2:"), "{enc}");
    assert_ne!(enc, GH_TOKEN);
    assert!(!enc.contains(GH_TOKEN));
    assert_eq!(&*ctx.state.keyring.decrypt(&enc).unwrap(), GH_TOKEN);

    // El listado no expone tokens.
    let (s, v) = ctx
        .request("GET", "/api/integrations", Some(&u), None)
        .await;
    assert_eq!(s, 200, "{v}");
    let gh = v
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["provider"] == "github")
        .unwrap();
    assert_eq!(gh["connected"], true);
    assert_eq!(gh["providerAccountId"], "4242");
    assert!(!v.to_string().contains(GH_TOKEN));
    assert!(!v.to_string().contains("enc:v2"));

    // Activity
    let n = env
        .count("SELECT count(*) FROM activity_log WHERE entity_id = $1 AND action = 'integration_linked'", &u.id)
        .await;
    assert_eq!(n, 1);

    // Desvincular
    let (s, _) = ctx
        .request("DELETE", "/api/integrations/github", Some(&u), None)
        .await;
    assert_eq!(s, 204);
    let n = env
        .count(
            "SELECT count(*) FROM oauth_accounts WHERE user_id = $1",
            &u.id,
        )
        .await;
    assert_eq!(n, 0);
}

#[tokio::test]
async fn oauth_state_mismatch_or_other_user_is_rejected() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let u = ctx.user("EDITOR", None).await;
    let other = ctx.user("EDITOR", None).await;

    let resp = get_raw(ctx, "/api/integrations/github/connect", &u.cookie).await;
    let state = query_param(&location(&resp), "state").unwrap();
    let cookie = set_cookie_pair(&resp, "kimeku_oauth_link").unwrap();

    // state distinto
    let resp = get_raw(
        ctx,
        "/api/integrations/github/callback?code=good-code&state=otro-state",
        &format!("{}; {cookie}", u.cookie),
    )
    .await;
    assert!(
        location(&resp).ends_with("error=invalid_state"),
        "{}",
        location(&resp)
    );
    // la cookie se borra
    assert!(set_cookie_pair(&resp, "kimeku_oauth_link").is_some());

    // sin cookie
    let resp = get_raw(
        ctx,
        &format!("/api/integrations/github/callback?code=good-code&state={state}"),
        &u.cookie,
    )
    .await;
    assert!(location(&resp).ends_with("error=invalid_state"));

    // cookie de otro usuario
    let resp = get_raw(
        ctx,
        &format!("/api/integrations/github/callback?code=good-code&state={state}"),
        &format!("{}; {cookie}", other.cookie),
    )
    .await;
    assert!(location(&resp).ends_with("error=invalid_state"));

    // cookie de otro proveedor
    let resp = get_raw(
        ctx,
        &format!("/api/integrations/gitlab/callback?code=good-code&state={state}"),
        &format!("{}; {cookie}", u.cookie),
    )
    .await;
    assert!(location(&resp).ends_with("error=invalid_state"));

    // cookie alterada
    let tampered = format!("{}A", cookie);
    let resp = get_raw(
        ctx,
        &format!("/api/integrations/github/callback?code=good-code&state={state}"),
        &format!("{}; {tampered}", u.cookie),
    )
    .await;
    assert!(location(&resp).ends_with("error=invalid_state"));

    assert!(
        env.mock.lock().unwrap().token_requests.is_empty(),
        "no se intercambió ningún código"
    );
    let n = env
        .count(
            "SELECT count(*) FROM oauth_accounts WHERE user_id = $1",
            &u.id,
        )
        .await;
    assert_eq!(n, 0);
}

#[tokio::test]
async fn oauth_requires_auth_and_internal_editor() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let (s, _) = ctx.request("GET", "/api/integrations", None, None).await;
    assert_eq!(s, 401);
    let (s, _) = ctx
        .request("GET", "/api/integrations/github/connect", None, None)
        .await;
    assert_eq!(s, 401);
    let viewer = ctx.user("VIEWER", None).await;
    let (s, _) = ctx
        .request(
            "GET",
            "/api/integrations/github/connect",
            Some(&viewer),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let client_id = ctx.client("Cliente").await;
    let client = ctx.user("CLIENT", Some(&client_id)).await;
    let (s, _) = ctx
        .request(
            "GET",
            "/api/integrations/github/connect",
            Some(&client),
            None,
        )
        .await;
    assert_eq!(s, 403);
    let (s, doc) = ctx.request("GET", "/api/openapi.json", None, None).await;
    assert_eq!(s, 200);
    for path in [
        "/api/integrations",
        "/api/integrations/{provider}/connect",
        "/api/integrations/{provider}/callback",
        "/api/integrations/webhooks/github",
        "/api/integrations/webhooks/gitlab",
        "/api/processes/{id}/repo-binding",
        "/api/processes/{id}/repo-binding/commit",
    ] {
        assert!(doc["paths"][path].is_object(), "falta {path} en OpenAPI");
    }
    assert_eq!(
        doc["paths"]["/api/processes/{id}/repo-binding/sync"]["post"]["tags"][0],
        "integraciones"
    );
    let editor = ctx.user("EDITOR", None).await;
    let (s, _) = ctx
        .request(
            "GET",
            "/api/integrations/bitbucket/connect",
            Some(&editor),
            None,
        )
        .await;
    assert_eq!(s, 404);
}

#[tokio::test]
async fn provider_account_linked_to_other_user_is_refused() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let a = ctx.user("EDITOR", None).await;
    let b = ctx.user("EDITOR", None).await;
    for (u, expected) in [(&a, "connected=github"), (&b, "error=account_in_use")] {
        let resp = get_raw(ctx, "/api/integrations/github/connect", &u.cookie).await;
        let state = query_param(&location(&resp), "state").unwrap();
        let cookie = set_cookie_pair(&resp, "kimeku_oauth_link").unwrap();
        let resp = get_raw(
            ctx,
            &format!("/api/integrations/github/callback?code=good-code&state={state}"),
            &format!("{}; {cookie}", u.cookie),
        )
        .await;
        assert!(location(&resp).ends_with(expected), "{}", location(&resp));
    }
    let owner: String =
        sqlx::query_scalar("SELECT user_id FROM oauth_accounts WHERE provider_account_id = '4242'")
            .fetch_one(&ctx.state.pool)
            .await
            .unwrap();
    assert_eq!(owner, a.id);
}

// ───────────────────────── Binding ─────────────────────────

#[tokio::test]
async fn binding_requires_linked_account_and_valid_paths() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let u = ctx.user("EDITOR", None).await;
    let pid = env.process(&u).await;
    let uri = format!("/api/processes/{pid}/repo-binding");
    let body = json!({"provider": "github", "repoFullName": REPO, "defaultBranch": "main", "basePath": "src"});

    let (s, v) = ctx.request("PUT", &uri, Some(&u), Some(body.clone())).await;
    assert_eq!(s, 400, "{v}");
    assert!(
        v["error"]["message"].as_str().unwrap().contains("GitHub"),
        "{v}"
    );

    env.link_github(&u).await;
    for bad in ["../x", "/etc", "a/../../b", "a//b", "a\\b"] {
        let mut b = body.clone();
        b["basePath"] = json!(bad);
        let (s, v) = ctx.request("PUT", &uri, Some(&u), Some(b)).await;
        assert_eq!(s, 400, "{bad}: {v}");
    }
    for bad in ["acme/../app", "acme", "acme/app/x", "acme/app?x"] {
        let mut b = body.clone();
        b["repoFullName"] = json!(bad);
        let (s, _) = ctx.request("PUT", &uri, Some(&u), Some(b)).await;
        assert_eq!(s, 400, "{bad}");
    }
    let mut b = body.clone();
    b["defaultBranch"] = json!("../main");
    assert_eq!(ctx.request("PUT", &uri, Some(&u), Some(b)).await.0, 400);
    let mut b = body.clone();
    b["baseUrl"] = json!("https://evil.example.com");
    assert_eq!(ctx.request("PUT", &uri, Some(&u), Some(b)).await.0, 400);

    // Repo inexistente o sin acceso
    let mut b = body.clone();
    b["repoFullName"] = json!("acme/otro");
    let (s, _) = ctx.request("PUT", &uri, Some(&u), Some(b)).await;
    assert_eq!(s, 400);

    let (s, v) = ctx.request("PUT", &uri, Some(&u), Some(body)).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["repoFullName"], REPO);
    assert_eq!(v["basePath"], "src");
    assert_eq!(v["webhookActive"], false);
    let n = env
        .count(
            "SELECT count(*) FROM activity_log WHERE entity_id = $1 AND action = 'repo_bound'",
            &pid,
        )
        .await;
    assert_eq!(n, 1);

    // Path traversal en la ruta del bloque: commit rechazado, sync no lo pide al proveedor.
    let bad_block = env.block(&pid, "../../etc/passwd", "x", None).await;
    let (s, v) = ctx
        .request(
            "POST",
            &format!("{uri}/commit"),
            Some(&u),
            Some(json!({"codeBlockId": bad_block, "message": "msg"})),
        )
        .await;
    assert_eq!(s, 400, "{v}");
    let (s, v) = ctx
        .request("POST", &format!("{uri}/sync"), Some(&u), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["blocks"][0]["status"], "error");
    assert!(
        env.mock
            .lock()
            .unwrap()
            .requested_paths
            .iter()
            .all(|p| !p.contains(".."))
    );

    // GET + DELETE
    let (s, v) = ctx
        .request("GET", &format!("{uri}?remote=false"), Some(&u), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["codeBlocks"].as_array().unwrap().len(), 1);
    let (s, _) = ctx.request("DELETE", &uri, Some(&u), None).await;
    assert_eq!(s, 204);
    assert_eq!(ctx.request("GET", &uri, Some(&u), None).await.0, 404);
}

#[tokio::test]
async fn binding_permissions_other_org_and_roles() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let editor = ctx.user("EDITOR", None).await;
    env.link_github(&editor).await;

    // Proceso de otra organización
    let other_org: String = sqlx::query_scalar(
        "INSERT INTO organizations (name, slug) VALUES ('Otra', 'otra') RETURNING id",
    )
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let foreign: String = sqlx::query_scalar(
        "INSERT INTO processes (org_id, title) VALUES ($1, 'Ajeno') RETURNING id",
    )
    .bind(&other_org)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    let body = json!({"provider": "github", "repoFullName": REPO});
    let uri = format!("/api/processes/{foreign}/repo-binding");
    assert_eq!(ctx.request("GET", &uri, Some(&editor), None).await.0, 404);
    assert_eq!(
        ctx.request("PUT", &uri, Some(&editor), Some(body.clone()))
            .await
            .0,
        404
    );
    assert_eq!(
        ctx.request("POST", &format!("{uri}/sync"), Some(&editor), None)
            .await
            .0,
        404
    );

    let pid = env.process(&editor).await;
    let uri = format!("/api/processes/{pid}/repo-binding");
    assert_eq!(
        ctx.request("PUT", &uri, None, Some(body.clone())).await.0,
        401
    );
    let viewer = ctx.user("VIEWER", None).await;
    assert_eq!(
        ctx.request("PUT", &uri, Some(&viewer), Some(body.clone()))
            .await
            .0,
        403
    );
    let client_id = ctx.client("Cliente").await;
    let client = ctx.user("CLIENT", Some(&client_id)).await;
    assert_eq!(ctx.request("GET", &uri, Some(&client), None).await.0, 404);

    let (s, v) = ctx.request("PUT", &uri, Some(&editor), Some(body)).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(
        v["defaultBranch"], "main",
        "toma la rama por defecto del repo"
    );
    assert_eq!(
        ctx.request("POST", &format!("{uri}/sync"), Some(&viewer), None)
            .await
            .0,
        403
    );
    assert_eq!(ctx.request("GET", &uri, Some(&viewer), None).await.0, 200);
}

#[tokio::test]
async fn webhook_creation_requires_https_and_stores_encrypted_secret() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let u = ctx.user("EDITOR", None).await;
    env.link_github(&u).await;
    let pid = env.process(&u).await;
    let uri = format!("/api/processes/{pid}/repo-binding");
    let (s, _) = ctx
        .request(
            "PUT",
            &uri,
            Some(&u),
            Some(json!({"provider": "github", "repoFullName": REPO})),
        )
        .await;
    assert_eq!(s, 200);
    let (s, v) = ctx
        .request("POST", &format!("{uri}/webhook"), Some(&u), None)
        .await;
    assert_eq!(s, 400, "{v}");
    assert!(v["error"]["message"].as_str().unwrap().contains("https"));

    // Misma BD, URL pública https.
    let mut cfg = (*ctx.state.config).clone();
    cfg.public_url = "https://kimeku.example.com".into();
    let mut state = ctx.state.clone();
    state.config = Arc::new(cfg);
    let https_ctx = TestCtx {
        app: kimeku_server::app(state.clone()),
        state,
        org_id: ctx.org_id.clone(),
        db_name: ctx.db_name.clone(),
    };
    let (s, v) = https_ctx
        .request("POST", &format!("{uri}/webhook"), Some(&u), None)
        .await;
    assert_eq!(s, 201, "{v}");
    assert_eq!(v["webhookId"], "77");
    assert_eq!(
        v["callbackUrl"],
        "https://kimeku.example.com/api/integrations/webhooks/github"
    );
    assert!(v.get("secret").is_none());

    let hook = env.mock.lock().unwrap().hooks[0].clone();
    assert_eq!(hook["events"], json!(["push"]));
    let sent_secret = hook["config"]["secret"].as_str().unwrap().to_string();
    let (enc, active): (String, bool) = sqlx::query_as(
        "SELECT webhook_secret_enc, webhook_active FROM repo_bindings WHERE process_id = $1",
    )
    .bind(&pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert!(active);
    assert!(enc.starts_with("enc:v2:"));
    assert!(!enc.contains(&sent_secret));
    assert_eq!(&*ctx.state.keyring.decrypt(&enc).unwrap(), &sent_secret);

    // Borrar el binding elimina el webhook del proveedor.
    assert_eq!(
        https_ctx.request("DELETE", &uri, Some(&u), None).await.0,
        204
    );
    assert_eq!(
        env.mock.lock().unwrap().deleted_hooks,
        vec!["77".to_string()]
    );
}

// ───────────────────────── Sync y commit ─────────────────────────

#[tokio::test]
async fn manual_sync_updates_cache_and_snapshots_version() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let u = ctx.user("EDITOR", None).await;
    env.link_github(&u).await;
    let pid = env.process(&u).await;
    let blk = env
        .block(&pid, "lib.rs", "fn viejo() {}", Some("sha-old"))
        .await;
    env.bind_with_secret(&pid, "github", REPO, &u, "s").await;
    env.put_file(
        "main",
        "src/lib.rs",
        "fn nuevo() {}",
        "sha-new",
        "c0ffee0000000000000000000000000000000001",
    );

    // Estado: desactualizado
    let uri = format!("/api/processes/{pid}/repo-binding");
    let (s, v) = ctx.request("GET", &uri, Some(&u), None).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["remoteChecked"], true);
    assert_eq!(v["codeBlocks"][0]["stale"], true);
    assert_eq!(v["codeBlocks"][0]["remoteSha"], "sha-new");

    let (s, v) = ctx
        .request("POST", &format!("{uri}/sync"), Some(&u), None)
        .await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["changed"], true);
    assert_eq!(v["version"], 2);
    assert_eq!(env.cached_code(&blk).await, "fn nuevo() {}");
    let (note, data, edited_by): (String, Value, Option<String>) = sqlx::query_as(
        "SELECT note, data, edited_by FROM process_versions WHERE process_id = $1 AND version = 1",
    )
    .bind(&pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert!(
        note.starts_with("Sincronizado desde GitHub c0ffee"),
        "{note}"
    );
    assert_eq!(
        data["codeBlocks"][0]["code"], "fn viejo() {}",
        "instantánea previa al cambio"
    );
    assert_eq!(edited_by.as_deref(), Some(u.id.as_str()));
    let kind: String = sqlx::query_scalar(
        "SELECT actor_kind FROM activity_log WHERE entity_id = $1 AND action = 'synced'",
    )
    .bind(&pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(kind, "user");

    // Segunda sincronización sin cambios: no crea versión.
    let (s, v) = ctx
        .request("POST", &format!("{uri}/sync"), Some(&u), None)
        .await;
    assert_eq!(s, 200);
    assert_eq!(v["changed"], false);
    assert_eq!(
        env.count(
            "SELECT count(*) FROM process_versions WHERE process_id = $1",
            &pid
        )
        .await,
        1
    );
    let (_, v) = ctx.request("GET", &uri, Some(&u), None).await;
    assert_eq!(v["codeBlocks"][0]["stale"], false);
}

#[tokio::test]
async fn commit_pushes_cached_code_with_optimistic_concurrency() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let u = ctx.user("EDITOR", None).await;
    env.link_github(&u).await;
    let pid = env.process(&u).await;
    env.bind_with_secret(&pid, "github", REPO, &u, "s").await;
    env.put_file("main", "src/a.rs", "remoto", "sha-1", "c1");
    let ok = env
        .block(&pid, "a.rs", "editado en kimeku", Some("sha-1"))
        .await;
    let uri = format!("/api/processes/{pid}/repo-binding/commit");

    let (s, v) = ctx
        .request(
            "POST",
            &uri,
            Some(&u),
            Some(json!({"codeBlockId": ok, "message": "docs: actualizar"})),
        )
        .await;
    assert_eq!(s, 200, "{v}");
    let new_sha = v["sha"].as_str().unwrap().to_string();
    {
        let m = env.mock.lock().unwrap();
        let f = &m.files[&("main".to_string(), "src/a.rs".to_string())];
        assert_eq!(f.0, "editado en kimeku");
        assert_eq!(m.writes[0]["sha"], "sha-1");
        assert_eq!(m.writes[0]["message"], "docs: actualizar");
    }
    let last: String = sqlx::query_scalar("SELECT last_sha FROM process_code_blocks WHERE id = $1")
        .bind(&ok)
        .fetch_one(&ctx.state.pool)
        .await
        .unwrap();
    assert_eq!(last, new_sha);
    assert_eq!(
        env.count(
            "SELECT count(*) FROM activity_log WHERE entity_id = $1 AND action = 'code_committed'",
            &pid
        )
        .await,
        1
    );

    // sha desactualizado → 409
    let stale = env.block(&pid, "a.rs", "otra edición", Some("sha-1")).await;
    let (s, v) = ctx
        .request(
            "POST",
            &uri,
            Some(&u),
            Some(json!({"codeBlockId": stale, "message": "x"})),
        )
        .await;
    assert_eq!(s, 409, "{v}");

    // Mensaje vacío, bloque inexistente, viewer
    let (s, _) = ctx
        .request(
            "POST",
            &uri,
            Some(&u),
            Some(json!({"codeBlockId": ok, "message": "  "})),
        )
        .await;
    assert_eq!(s, 400);
    let (s, _) = ctx
        .request(
            "POST",
            &uri,
            Some(&u),
            Some(json!({"codeBlockId": "no-existe", "message": "x"})),
        )
        .await;
    assert_eq!(s, 404);
    let viewer = ctx.user("VIEWER", None).await;
    let (s, _) = ctx
        .request(
            "POST",
            &uri,
            Some(&viewer),
            Some(json!({"codeBlockId": ok, "message": "x"})),
        )
        .await;
    assert_eq!(s, 403);
}

// ───────────────────────── Webhooks entrantes ─────────────────────────

#[tokio::test]
async fn github_webhook_signature_branch_and_sync() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let u = ctx.user("EDITOR", None).await;
    env.link_github(&u).await;
    let pid = env.process(&u).await;
    let blk = env.block(&pid, "main.rs", "viejo", None).await;
    let secret = "secreto-del-webhook-0123456789";
    env.bind_with_secret(&pid, "github", REPO, &u, secret).await;
    env.put_file(
        "main",
        "src/main.rs",
        "nuevo desde push",
        "blob-9",
        "abcdef1234567890abcdef1234567890abcdef12",
    );

    let after = "abcdef1234567890abcdef1234567890abcdef12";
    let body = push_body("main", after);

    // Firma inválida / ausente / repo no vinculado → 401 sin detalles
    let bad = github_signature(b"otro-secreto", body.as_bytes());
    let st = env
        .webhook(
            "github",
            &[
                ("x-github-event", "push".into()),
                ("x-hub-signature-256", bad),
            ],
            &body,
        )
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let st = env
        .webhook("github", &[("x-github-event", "push".into())], &body)
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let unbound =
        json!({"ref": "refs/heads/main", "after": after, "repository": {"full_name": "otro/repo"}})
            .to_string();
    let sig = github_signature(secret.as_bytes(), unbound.as_bytes());
    let st = env
        .webhook(
            "github",
            &[
                ("x-github-event", "push".into()),
                ("x-hub-signature-256", sig),
            ],
            &unbound,
        )
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    // Cuerpo alterado con firma del original
    let sig = github_signature(secret.as_bytes(), body.as_bytes());
    let altered = body.replace("main", "main ");
    let st = env
        .webhook(
            "github",
            &[
                ("x-github-event", "push".into()),
                ("x-hub-signature-256", sig.clone()),
            ],
            &altered,
        )
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);

    // Push a otra rama → ignorado
    let other = push_body("develop", after);
    let sig_other = github_signature(secret.as_bytes(), other.as_bytes());
    let st = env
        .webhook(
            "github",
            &[
                ("x-github-event", "push".into()),
                ("x-hub-signature-256", sig_other),
            ],
            &other,
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    // Evento que no es push (ping) → ignorado
    let st = env
        .webhook(
            "github",
            &[
                ("x-github-event", "ping".into()),
                ("x-hub-signature-256", sig.clone()),
            ],
            &body,
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    assert_eq!(env.cached_code(&blk).await, "viejo");
    assert_eq!(
        env.count(
            "SELECT count(*) FROM process_versions WHERE process_id = $1",
            &pid
        )
        .await,
        0
    );

    // Push válido a la rama vinculada
    let st = env
        .webhook(
            "github",
            &[
                ("x-github-event", "push".into()),
                ("x-hub-signature-256", sig),
            ],
            &body,
        )
        .await;
    assert_eq!(st, StatusCode::ACCEPTED);
    let mut code = String::new();
    for _ in 0..100 {
        code = env.cached_code(&blk).await;
        if code == "nuevo desde push" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(code, "nuevo desde push");
    let mut versions = 0;
    for _ in 0..40 {
        versions = env
            .count(
                "SELECT count(*) FROM activity_log WHERE entity_id = $1 AND action = 'synced'",
                &pid,
            )
            .await;
        if versions > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(versions, 1);
    let (note, edited_by): (String, Option<String>) = sqlx::query_as(
        "SELECT note, edited_by FROM process_versions WHERE process_id = $1 AND version = 1",
    )
    .bind(&pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert!(note.contains("abcdef123456"), "{note}");
    assert!(edited_by.is_none());
    let (kind, actor, reason): (String, Option<String>, Option<String>) = sqlx::query_as(
        "SELECT actor_kind, actor_id, reason FROM activity_log WHERE entity_id = $1 AND action = 'synced'",
    )
    .bind(&pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(kind, "system");
    assert!(actor.is_none());
    assert!(reason.unwrap().contains("abcdef123456"));
    let (version, last_commit): (i32, Option<String>) = sqlx::query_as(
        "SELECT p.version, cb.last_commit_sha FROM processes p JOIN process_code_blocks cb ON cb.process_id = p.id WHERE p.id = $1",
    )
    .bind(&pid)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert_eq!(version, 2);
    assert_eq!(last_commit.as_deref(), Some(after));
}

#[tokio::test]
async fn gitlab_webhook_token_and_refresh() {
    let Some(env) = setup().await else { return };
    let ctx = &env.ctx;
    let u = ctx.user("EDITOR", None).await;
    let repo = "grupo/sub/proyecto";
    // Cuenta GitLab con token expirado y refresh token.
    sqlx::query(
        "INSERT INTO oauth_accounts (user_id, provider, provider_account_id, access_token_enc, refresh_token_enc, expires_at)
         VALUES ($1, 'gitlab', '99', $2, $3, now() - interval '1 hour')",
    )
    .bind(&u.id)
    .bind(ctx.state.keyring.encrypt(GL_OLD_TOKEN).unwrap())
    .bind(ctx.state.keyring.encrypt("gl-refresh-1").unwrap())
    .execute(&ctx.state.pool)
    .await
    .unwrap();
    let pid = env.process(&u).await;
    let blk = env.block(&pid, "x.py", "print(1)", None).await;
    let secret = "token-gitlab-abcdef";
    env.bind_with_secret(&pid, "gitlab", repo, &u, secret).await;
    env.put_file("main", "src/x.py", "print(2)", "blob-gl", "fedcba");

    let body = |branch: &str| {
        json!({"object_kind": "push", "ref": format!("refs/heads/{branch}"), "after": "fedcba",
               "project": {"path_with_namespace": repo}})
        .to_string()
    };
    let st = env
        .webhook(
            "gitlab",
            &[
                ("x-gitlab-event", "Push Hook".into()),
                ("x-gitlab-token", "malo".into()),
            ],
            &body("main"),
        )
        .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    let st = env
        .webhook(
            "gitlab",
            &[
                ("x-gitlab-event", "Push Hook".into()),
                ("x-gitlab-token", secret.into()),
            ],
            &body("otra"),
        )
        .await;
    assert_eq!(st, StatusCode::NO_CONTENT);
    let st = env
        .webhook(
            "gitlab",
            &[
                ("x-gitlab-event", "Push Hook".into()),
                ("x-gitlab-token", secret.into()),
            ],
            &body("main"),
        )
        .await;
    assert_eq!(st, StatusCode::ACCEPTED);
    let mut code = String::new();
    for _ in 0..100 {
        code = env.cached_code(&blk).await;
        if code == "print(2)" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(code, "print(2)");
    // El token se renovó y se guardó cifrado.
    let (access, refresh): (String, String) = sqlx::query_as(
        "SELECT access_token_enc, refresh_token_enc FROM oauth_accounts WHERE user_id = $1 AND provider = 'gitlab'",
    )
    .bind(&u.id)
    .fetch_one(&ctx.state.pool)
    .await
    .unwrap();
    assert!(access.starts_with("enc:v2:"));
    assert_eq!(&*ctx.state.keyring.decrypt(&access).unwrap(), GL_NEW_TOKEN);
    assert_eq!(
        &*ctx.state.keyring.decrypt(&refresh).unwrap(),
        "gl-refresh-2"
    );
    let m = env.mock.lock().unwrap();
    assert!(
        m.gitlab_file_tokens
            .iter()
            .all(|t| t == &format!("Bearer {GL_NEW_TOKEN}"))
    );
}

#[tokio::test]
async fn webhook_deliveries_are_deduplicated() {
    let Some(env) = setup().await else { return };
    let u = env.ctx.user("EDITOR", None).await;
    env.link_github(&u).await;
    let pid = env.process(&u).await;
    let blk = env.block(&pid, "main.rs", "viejo", None).await;
    let secret = "secreto-del-webhook-dedupe-0123";
    env.bind_with_secret(&pid, "github", REPO, &u, secret).await;
    let c1 = "1111111111111111111111111111111111111111";
    env.put_file("main", "src/main.rs", "versión 1", "blob-1", c1);
    let body = push_body("main", c1);
    let sig = github_signature(secret.as_bytes(), body.as_bytes());
    let delivery = format!("dedupe-{}", uuid::Uuid::now_v7());
    let headers = |d: &str| {
        vec![
            ("x-github-event", "push".to_string()),
            ("x-hub-signature-256", sig.clone()),
            ("x-github-delivery", d.to_string()),
        ]
    };
    assert_eq!(
        env.webhook("github", &headers(&delivery), &body).await,
        StatusCode::ACCEPTED
    );
    let mut code = String::new();
    for _ in 0..100 {
        code = env.cached_code(&blk).await;
        if code == "versión 1" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(code, "versión 1");

    // La misma entrega repetida (reintento o reenvío malicioso) se acepta sin sincronizar.
    env.put_file("main", "src/main.rs", "versión 2", "blob-2", c1);
    assert_eq!(
        env.webhook("github", &headers(&delivery), &body).await,
        StatusCode::ACCEPTED
    );
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(env.cached_code(&blk).await, "versión 1");

    // Una entrega nueva sí sincroniza.
    let d2 = format!("dedupe-{}", uuid::Uuid::now_v7());
    assert_eq!(
        env.webhook("github", &headers(&d2), &body).await,
        StatusCode::ACCEPTED
    );
    for _ in 0..100 {
        code = env.cached_code(&blk).await;
        if code == "versión 2" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(code, "versión 2");
}

#[tokio::test]
async fn inbound_webhooks_are_rate_limited_per_ip() {
    let Some(env) = setup().await else { return };
    let req = |ip: &str| {
        let mut r = Request::builder()
            .method("POST")
            .uri("/api/integrations/webhooks/gitlab")
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from("{}"))
            .unwrap();
        let addr: std::net::SocketAddr = format!("{ip}:5555").parse().unwrap();
        r.extensions_mut().insert(axum::extract::ConnectInfo(addr));
        r
    };
    let ip = "198.51.100.23";
    for _ in 0..kimeku_server::routes::integrations::INBOUND_IP_RATE_LIMIT_PER_MIN {
        assert_eq!(
            env.ctx.raw(req(ip)).await.status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        env.ctx.raw(req(ip)).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        env.ctx.raw(req("198.51.100.24")).await.status(),
        StatusCode::UNAUTHORIZED
    );
}
