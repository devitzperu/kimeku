//! Configuración de Kimeku.
//!
//! Orden de prioridad (de menor a mayor):
//! 1. valores por defecto
//! 2. `kimeku.toml` (ajustes no secretos)
//! 3. `secrets.env` (secretos, `KIMEKU_*=valor`, permisos 0600)
//! 4. variables de entorno `KIMEKU_*` (útil en servicios y contenedores)
//!
//! Todos los campos son planos: `KIMEKU_DATABASE_URL` ↔ `database_url`.

use std::collections::BTreeMap;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

use figment::Figment;
use figment::providers::{Env, Format, Serialized, Toml};
use serde::{Deserialize, Serialize};

use crate::crypto::{CryptoError, EncryptionKey, Keyring};

pub use sqlx::types::ipnet::IpNet;

pub const CONFIG_FILE: &str = "kimeku.toml";
pub const SECRETS_FILE: &str = "secrets.env";
pub const ENV_PREFIX: &str = "KIMEKU_";

/// Versión mínima de PostgreSQL soportada (major).
pub const PG_MIN_MAJOR: u32 = 18;
/// Versión recomendada de PostgreSQL (major).
pub const PG_RECOMMENDED_MAJOR: u32 = 19;

#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// URL pública (para enlaces, OAuth y cookies seguras). Ej: https://kimeku.miempresa.com
    pub public_url: String,
    pub host: String,
    pub port: u16,

    /// URL completa de PostgreSQL. Si está vacía se arma con `db_*`.
    pub database_url: Option<String>,
    pub db_host: String,
    pub db_port: u16,
    pub db_user: String,
    pub db_password: Option<String>,
    pub db_name: String,
    /// Parámetros extra, p. ej. `sslmode=require`.
    pub db_params: Option<String>,
    pub db_max_connections: u32,

    /// Directorio de datos (archivos subidos).
    pub data_dir: PathBuf,
    pub max_upload_mb: u64,

    /// Registro abierto (por defecto: solo por invitación).
    pub open_signup: bool,
    /// Horas de vida de una sesión.
    pub session_ttl_hours: i64,

    /// Llavero de sesiones: `kid:secreto,kid:secreto` (el primero firma, todos verifican).
    pub session_keys: Option<String>,
    /// Llavero de cifrado: `kid:base64,kid:base64` (el primero cifra, todos descifran).
    pub encryption_keys: Option<String>,
    /// Clave de la v0 (`INTEGRATIONS_ENCRYPTION_KEY`) para leer datos `enc:v1:` al migrar.
    pub legacy_encryption_key: Option<String>,

    pub vapid_public_key: Option<String>,
    pub vapid_private_key: Option<String>,
    pub vapid_subject: Option<String>,

    pub github_client_id: Option<String>,
    pub github_client_secret: Option<String>,
    pub gitlab_client_id: Option<String>,
    pub gitlab_client_secret: Option<String>,
    pub gitlab_base_url: Option<String>,
    /// Base web/OAuth de GitHub (por defecto `https://github.com`; GitHub Enterprise o tests).
    pub github_base_url: Option<String>,
    /// Base de la API de GitHub (por defecto `https://api.github.com`).
    pub github_api_url: Option<String>,

    /// Proxies inversos de confianza (CIDR, p. ej. `["127.0.0.1/32", "10.0.0.0/8"]`; en
    /// variables de entorno, separados por comas). Vacío por defecto.
    ///
    /// Solo si la conexión TCP llega desde una de estas redes se lee la IP del cliente de
    /// `X-Forwarded-For` (o `Forwarded`): se toma la entrada más a la derecha que no sea un
    /// proxy de confianza. En otro caso esas cabeceras se ignoran (un cliente podría
    /// falsificarlas). Sin configurarlo, detrás de un proxy todas las peticiones
    /// comparten la IP del proxy y los límites de intentos por IP se aplican a todos a la vez.
    #[serde(deserialize_with = "de_string_list")]
    pub trusted_proxies: Vec<String>,
    /// Sirve la referencia interactiva `/docs` y `/api/openapi.json` (por defecto sí).
    pub enable_docs: bool,

    /// Desactiva el planificador interno (alarmas, limpieza, cola de flows).
    pub disable_scheduler: bool,
    /// `pretty` | `json`
    pub log_format: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            public_url: "http://localhost:3000".into(),
            host: "127.0.0.1".into(),
            port: 3000,
            database_url: None,
            db_host: "localhost".into(),
            db_port: 5432,
            db_user: "kimeku".into(),
            db_password: None,
            db_name: "kimeku".into(),
            db_params: None,
            db_max_connections: 20,
            data_dir: PathBuf::from("./data"),
            max_upload_mb: 25,
            open_signup: false,
            session_ttl_hours: 24 * 14,
            session_keys: None,
            encryption_keys: None,
            legacy_encryption_key: None,
            vapid_public_key: None,
            vapid_private_key: None,
            vapid_subject: None,
            github_client_id: None,
            github_client_secret: None,
            gitlab_client_id: None,
            gitlab_client_secret: None,
            gitlab_base_url: None,
            github_base_url: None,
            github_api_url: None,
            trusted_proxies: Vec::new(),
            enable_docs: true,
            disable_scheduler: false,
            log_format: "pretty".into(),
        }
    }
}

impl std::fmt::Debug for Config {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Nunca imprimir secretos.
        f.debug_struct("Config")
            .field("public_url", &self.public_url)
            .field("host", &self.host)
            .field("port", &self.port)
            .field("db_host", &self.db_host)
            .field("db_name", &self.db_name)
            .field("data_dir", &self.data_dir)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("configuración inválida: {0}")]
    Invalid(String),
    #[error("no se pudo leer {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(transparent)]
    Figment(#[from] Box<figment::Error>),
    #[error(transparent)]
    Crypto(#[from] CryptoError),
}

/// Lee un archivo `KEY=valor` (comentarios con `#`, comillas opcionales).
pub fn parse_env_file(content: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let k = k.trim();
        let mut v = v.trim();
        if v.len() >= 2
            && ((v.starts_with('"') && v.ends_with('"'))
                || (v.starts_with('\'') && v.ends_with('\'')))
        {
            v = &v[1..v.len() - 1];
        }
        if !k.is_empty() {
            out.insert(k.to_string(), v.to_string());
        }
    }
    out
}

impl Config {
    /// Carga la configuración desde `dir` (normalmente el directorio actual).
    pub fn load(dir: &Path) -> Result<Self, ConfigError> {
        let mut fig = Figment::from(Serialized::defaults(Config::default()))
            .merge(Toml::file(dir.join(CONFIG_FILE)));

        let secrets_path = dir.join(SECRETS_FILE);
        if secrets_path.exists() {
            let content =
                std::fs::read_to_string(&secrets_path).map_err(|source| ConfigError::Io {
                    path: secrets_path.clone(),
                    source,
                })?;
            let map: BTreeMap<String, String> = parse_env_file(&content)
                .into_iter()
                .filter_map(|(k, v)| {
                    k.strip_prefix(ENV_PREFIX)
                        .map(|k| (k.to_ascii_lowercase(), v))
                })
                .collect();
            fig = fig.merge(Serialized::globals(map));
        }
        fig = fig.merge(Env::prefixed(ENV_PREFIX));

        let cfg: Config = fig.extract().map_err(Box::new)?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn validate(&self) -> Result<(), ConfigError> {
        let u = url::Url::parse(&self.public_url)
            .map_err(|e| ConfigError::Invalid(format!("public_url '{}': {e}", self.public_url)))?;
        if u.scheme() != "http" && u.scheme() != "https" {
            return Err(ConfigError::Invalid("public_url debe ser http(s)".into()));
        }
        if self.max_upload_mb == 0 || self.max_upload_mb > 1024 {
            return Err(ConfigError::Invalid(
                "max_upload_mb debe estar entre 1 y 1024".into(),
            ));
        }
        if self.session_ttl_hours <= 0 {
            return Err(ConfigError::Invalid(
                "session_ttl_hours debe ser > 0".into(),
            ));
        }
        for p in &self.trusted_proxies {
            parse_cidr(p).ok_or_else(|| {
                ConfigError::Invalid(format!(
                    "trusted_proxies: '{p}' no es una IP ni una red CIDR válida"
                ))
            })?;
        }
        Ok(())
    }

    /// Redes de `trusted_proxies` ya interpretadas (las inválidas se descartan; `validate`
    /// las rechaza al cargar).
    pub fn trusted_proxy_nets(&self) -> Vec<IpNet> {
        self.trusted_proxies
            .iter()
            .filter_map(|p| parse_cidr(p))
            .collect()
    }

    /// ¿La URL pública es https? (cookies `Secure`)
    pub fn is_https(&self) -> bool {
        self.public_url.starts_with("https://")
    }

    /// URL de conexión a PostgreSQL (contiene la contraseña: no imprimir).
    pub fn database_url(&self) -> String {
        if let Some(u) = self
            .database_url
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            return u.to_string();
        }
        let mut url = url::Url::parse("postgresql://localhost/").expect("url base");
        let _ = url.set_host(Some(&self.db_host));
        let _ = url.set_port(Some(self.db_port));
        let _ = url.set_username(&self.db_user);
        if let Some(p) = &self.db_password {
            let _ = url.set_password(Some(p));
        }
        url.set_path(&self.db_name);
        if let Some(params) = self
            .db_params
            .as_deref()
            .map(|p| p.trim_start_matches(['?', '&']))
            .filter(|p| !p.is_empty())
        {
            url.set_query(Some(params));
        }
        url.to_string()
    }

    /// URL de PostgreSQL sin contraseña (para mostrar).
    pub fn database_url_redacted(&self) -> String {
        match url::Url::parse(&self.database_url()) {
            Ok(mut u) => {
                if u.password().is_some() {
                    let _ = u.set_password(Some("••••"));
                }
                u.to_string()
            }
            Err(_) => "(url inválida)".into(),
        }
    }

    /// Llavero de cifrado a partir de `encryption_keys` (+ clave legada v0 si existe).
    pub fn keyring(&self) -> Result<Keyring, ConfigError> {
        let raw = self
            .encryption_keys
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                ConfigError::Invalid(
                    "falta KIMEKU_ENCRYPTION_KEYS (ejecuta: kimeku secrets rotate encryption)"
                        .into(),
                )
            })?;
        let keys = parse_keyring(raw)?
            .into_iter()
            .map(|(kid, v)| EncryptionKey::new(&kid, &v))
            .collect::<Result<Vec<_>, _>>()?;
        let legacy = self
            .legacy_encryption_key
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|k| EncryptionKey::new("v1", k))
            .transpose()?;
        Ok(Keyring::new(keys).with_legacy_v1(legacy))
    }

    /// Llavero de sesiones: `(kid, secreto)`; el primero es el activo.
    pub fn session_keyring(&self) -> Result<Vec<(String, String)>, ConfigError> {
        let raw = self
            .session_keys
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| {
                ConfigError::Invalid(
                    "falta KIMEKU_SESSION_KEYS (ejecuta: kimeku secrets rotate session)".into(),
                )
            })?;
        let ring = parse_keyring(raw)?;
        for (kid, secret) in &ring {
            if secret.len() < 64 {
                return Err(ConfigError::Invalid(format!(
                    "la clave de sesión '{kid}' es demasiado corta (mínimo 64 caracteres)"
                )));
            }
        }
        Ok(ring)
    }
}

/// `10.0.0.0/8`, `fd00::/8` o una IP suelta (equivale a /32 o /128).
pub fn parse_cidr(raw: &str) -> Option<IpNet> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }
    if raw.contains('/') {
        // `trunc`: 10.1.2.3/8 se interpreta como 10.0.0.0/8.
        raw.parse::<IpNet>().ok().map(|n| n.trunc())
    } else {
        raw.parse::<IpAddr>().ok().map(IpNet::from)
    }
}

/// Acepta una lista (`["a", "b"]`, TOML) o un texto separado por comas (variables de entorno).
fn de_string_list<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        Many(Vec<String>),
        One(String),
    }
    Ok(match OneOrMany::deserialize(d)? {
        OneOrMany::Many(v) => v,
        OneOrMany::One(s) => s
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|p| p.trim().trim_matches(['"', '\'']).to_string())
            .filter(|p| !p.is_empty())
            .collect(),
    })
}

/// `kid:valor,kid:valor` → lista ordenada. Error si hay kids repetidos.
pub fn parse_keyring(raw: &str) -> Result<Vec<(String, String)>, ConfigError> {
    let mut out: Vec<(String, String)> = Vec::new();
    for part in raw.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let (kid, value) = part.split_once(':').ok_or_else(|| {
            ConfigError::Invalid("formato de llavero: kid:valor,kid:valor".into())
        })?;
        if out.iter().any(|(k, _)| k == kid) {
            return Err(ConfigError::Invalid(format!(
                "kid repetido en llavero: {kid}"
            )));
        }
        out.push((kid.to_string(), value.to_string()));
    }
    if out.is_empty() {
        return Err(ConfigError::Invalid("llavero vacío".into()));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_url_from_parts_escapes_password() {
        let cfg = Config {
            db_password: Some("p@ss:/w".into()),
            db_params: Some("?sslmode=require".into()),
            ..Default::default()
        };
        let url = cfg.database_url();
        assert!(url.starts_with("postgresql://kimeku:p%40ss%3A%2Fw@localhost:5432/kimeku"));
        assert!(url.ends_with("?sslmode=require"));
        assert!(!cfg.database_url_redacted().contains("p%40ss"));
    }

    #[test]
    fn load_merges_files_and_env_file() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(CONFIG_FILE),
            "port = 4000\npublic_url = \"https://k.example.com\"\n",
        )
        .unwrap();
        std::fs::write(
            dir.path().join(SECRETS_FILE),
            "# secretos\nKIMEKU_DB_PASSWORD=\"abc\"\nOTRA=ignorada\n",
        )
        .unwrap();
        let cfg = Config::load(dir.path()).unwrap();
        assert_eq!(cfg.port, 4000);
        assert!(cfg.is_https());
        assert_eq!(cfg.db_password.as_deref(), Some("abc"));
    }

    #[test]
    fn trusted_proxies_from_toml_and_env_string() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(CONFIG_FILE),
            "trusted_proxies = [\"127.0.0.1\", \"10.0.0.0/8\"]\nenable_docs = false\n",
        )
        .unwrap();
        let cfg = Config::load(dir.path()).unwrap();
        assert_eq!(cfg.trusted_proxy_nets().len(), 2);
        assert!(!cfg.enable_docs);

        std::fs::write(
            dir.path().join(CONFIG_FILE),
            "trusted_proxies = \"192.168.0.0/16, ::1\"\n",
        )
        .unwrap();
        let cfg = Config::load(dir.path()).unwrap();
        assert_eq!(cfg.trusted_proxies, vec!["192.168.0.0/16", "::1"]);
        assert!(cfg.enable_docs);

        std::fs::write(
            dir.path().join(CONFIG_FILE),
            "trusted_proxies = [\"nope\"]\n",
        )
        .unwrap();
        assert!(Config::load(dir.path()).is_err());
        assert_eq!(parse_cidr("10.1.2.3/8").unwrap().to_string(), "10.0.0.0/8");
    }

    #[test]
    fn keyring_parsing() {
        assert_eq!(parse_keyring("a:1, b:2").unwrap().len(), 2);
        assert!(parse_keyring("a:1,a:2").is_err());
        assert!(parse_keyring("sin-separador").is_err());
    }
}
