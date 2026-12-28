use std::sync::Arc;

use kimeku_core::Config;
use kimeku_core::crypto::Keyring;
use sqlx::PgPool;

/// Estado compartido por todos los handlers. Barato de clonar.
#[derive(Clone)]
pub struct AppState {
    pub pool: PgPool,
    pub config: Arc<Config>,
    /// Llavero de cifrado (tokens OAuth, secretos de webhooks).
    pub keyring: Arc<Keyring>,
    /// Llavero de sesiones `(kid, secreto)`; el primero es el activo.
    pub session_keys: Arc<Vec<(String, String)>>,
    /// Cliente HTTP para GitHub/GitLab, nodos HTTP de flows, etc.
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(pool: PgPool, config: Config) -> anyhow::Result<Self> {
        let keyring = config.keyring()?;
        let session_keys = config.session_keyring()?;
        let http = reqwest::Client::builder()
            .user_agent(concat!("kimeku/", env!("CARGO_PKG_VERSION")))
            .timeout(std::time::Duration::from_secs(30))
            .build()?;
        Ok(Self {
            pool,
            config: Arc::new(config),
            keyring: Arc::new(keyring),
            session_keys: Arc::new(session_keys),
            http,
        })
    }
}
