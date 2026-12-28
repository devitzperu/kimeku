//! Núcleo compartido de Kimeku.
//!
//! - [`config`]: configuración (kimeku.toml + secrets.env + variables KIMEKU_*).
//! - [`db`]: pool de PostgreSQL, migraciones embebidas y validación de requisitos.
//! - [`crypto`]: aleatoriedad, hashes, cifrado AES-256-GCM con llavero versionado.
//! - [`password`]: Argon2id (nuevo) y verificación de bcrypt (legado v0).
//! - [`ids`]: identificadores (UUIDv7 como texto).

pub mod config;
pub mod crypto;
pub mod db;
pub mod ids;
pub mod password;

pub use config::Config;

/// Versión del binario (de Cargo).
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
