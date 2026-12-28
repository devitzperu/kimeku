//! Edición segura de `secrets.env`.
//!
//! - Conserva comentarios, orden y líneas que no se tocan.
//! - Escribe de forma atómica (archivo temporal `0600` en el mismo directorio + `rename`).
//! - Copia de seguridad `secrets.env.bak-<fecha>` (`0600`) antes de cada cambio.
//! - Rechaza archivos con permisos para el grupo u otros usuarios.
//! - Rotación de llaveros (`kid:valor,kid:valor`): el primero es el activo.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use crate::config::parse_keyring;

/// Permisos exigidos para archivos con secretos.
pub const SECRET_FILE_MODE: u32 = 0o600;

#[derive(Debug, thiserror::Error)]
pub enum SecretsFileError {
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error(
        "{path} tiene permisos {mode:04o}: otros usuarios pueden leerlo. Corrige con: chmod 600 {path}"
    )]
    InsecurePermissions { path: PathBuf, mode: u32 },
    #[error("{path} no es un archivo regular")]
    NotAFile { path: PathBuf },
    #[error("valor inválido para {key}: {reason}")]
    InvalidValue { key: String, reason: String },
    #[error("llavero inválido: {0}")]
    Keyring(String),
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> SecretsFileError + '_ {
    move |source| SecretsFileError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Comprueba que `path` (si existe) sea un archivo regular sin permisos para grupo/otros.
/// Devuelve `Ok(false)` si no existe.
pub fn check_permissions(path: &Path) -> Result<bool, SecretsFileError> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(io_err(path)(e)),
    };
    if !meta.file_type().is_file() {
        return Err(SecretsFileError::NotAFile {
            path: path.to_path_buf(),
        });
    }
    let mode = meta.permissions().mode() & 0o7777;
    if mode & 0o077 != 0 {
        return Err(SecretsFileError::InsecurePermissions {
            path: path.to_path_buf(),
            mode,
        });
    }
    Ok(true)
}

/// Contenido de `secrets.env` como líneas, con edición por clave.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SecretsFile {
    lines: Vec<String>,
}

fn line_key(line: &str) -> Option<&str> {
    let t = line.trim_start();
    if t.starts_with('#') {
        return None;
    }
    let t = t.strip_prefix("export ").unwrap_or(t);
    let (k, _) = t.split_once('=')?;
    let k = k.trim();
    (!k.is_empty()).then_some(k)
}

fn validate_value(key: &str, value: &str) -> Result<(), SecretsFileError> {
    let bad = |reason: &str| SecretsFileError::InvalidValue {
        key: key.to_string(),
        reason: reason.to_string(),
    };
    if !key
        .chars()
        .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
        || key.is_empty()
    {
        return Err(bad("nombre de variable inválido"));
    }
    if value.is_empty() {
        return Err(bad("vacío"));
    }
    if value
        .chars()
        .any(|c| c.is_control() || c.is_whitespace() || c == '"' || c == '\'' || c == '#')
    {
        return Err(bad(
            "no puede contener espacios, comillas, '#' ni caracteres de control",
        ));
    }
    Ok(())
}

impl SecretsFile {
    pub fn parse(content: &str) -> Self {
        Self {
            lines: content.lines().map(str::to_string).collect(),
        }
    }

    /// Lee el archivo (exige permisos seguros). Si no existe, devuelve uno vacío.
    pub fn load(path: &Path) -> Result<Self, SecretsFileError> {
        if !check_permissions(path)? {
            return Ok(Self::default());
        }
        let content = fs::read_to_string(path).map_err(io_err(path))?;
        Ok(Self::parse(&content))
    }

    pub fn render(&self) -> String {
        let mut s = self.lines.join("\n");
        s.push('\n');
        s
    }

    /// Valor de `key` (última aparición, como en `parse_env_file`).
    pub fn get(&self, key: &str) -> Option<String> {
        crate::config::parse_env_file(&self.render()).remove(key)
    }

    /// ¿Hay alguna variable definida (además de comentarios)?
    pub fn has_entries(&self) -> bool {
        self.lines.iter().any(|l| line_key(l).is_some())
    }

    pub fn contains(&self, key: &str) -> bool {
        self.get(key).is_some_and(|v| !v.trim().is_empty())
    }

    /// Reemplaza la primera línea de `key` (y elimina duplicados) o la agrega al final.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), SecretsFileError> {
        validate_value(key, value)?;
        let new_line = format!("{key}={value}");
        let mut replaced = false;
        self.lines.retain_mut(|line| {
            if line_key(line) == Some(key) {
                if replaced {
                    return false;
                }
                *line = new_line.clone();
                replaced = true;
            }
            true
        });
        if !replaced {
            self.lines.push(new_line);
        }
        Ok(())
    }

    /// Elimina todas las líneas de `key`. Devuelve si había alguna.
    pub fn remove(&mut self, key: &str) -> bool {
        let before = self.lines.len();
        self.lines.retain(|l| line_key(l) != Some(key));
        before != self.lines.len()
    }

    pub fn push_comment(&mut self, comment: &str) {
        for l in comment.lines() {
            self.lines.push(format!("# {l}").trim_end().to_string());
        }
    }

    /// Escribe de forma atómica con permisos `0600`.
    pub fn write_atomic(&self, path: &Path) -> Result<(), SecretsFileError> {
        write_atomic_0600(path, self.render().as_bytes())
    }
}

/// Escribe `data` en `path` de forma atómica: temporal `0600` en el mismo directorio,
/// `fsync`, `rename` y `fsync` del directorio.
pub fn write_atomic_0600(path: &Path, data: &[u8]) -> Result<(), SecretsFileError> {
    let dir = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "secrets".into());
    let mut suffix = [0u8; 6];
    crate::crypto::fill_random(&mut suffix);
    let tmp = dir.join(format!(".{name}.tmp-{}", hex::encode(suffix)));
    let result = (|| {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(SECRET_FILE_MODE)
            .open(&tmp)
            .map_err(io_err(&tmp))?;
        // por si el umask o el sistema de archivos ignoró `mode`
        f.set_permissions(fs::Permissions::from_mode(SECRET_FILE_MODE))
            .map_err(io_err(&tmp))?;
        f.write_all(data).map_err(io_err(&tmp))?;
        f.sync_all().map_err(io_err(&tmp))?;
        fs::rename(&tmp, path).map_err(io_err(path))?;
        if let Ok(d) = fs::File::open(dir) {
            let _ = d.sync_all();
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// Sello de tiempo para nombres de archivo: `20261228T153000Z`.
pub fn file_timestamp() -> String {
    jiff::Timestamp::now()
        .strftime("%Y%m%dT%H%M%SZ")
        .to_string()
}

/// Copia `path` a `<path>.bak-<fecha>` con permisos `0600`. `None` si `path` no existe.
pub fn backup(path: &Path) -> Result<Option<PathBuf>, SecretsFileError> {
    if !path.exists() {
        return Ok(None);
    }
    let data = fs::read(path).map_err(io_err(path))?;
    let base = format!("{}.bak-{}", path.display(), file_timestamp());
    let mut target = PathBuf::from(&base);
    let mut n = 1;
    while target.exists() {
        target = PathBuf::from(format!("{base}-{n}"));
        n += 1;
    }
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(SECRET_FILE_MODE)
        .open(&target)
        .map_err(io_err(&target))?;
    f.set_permissions(fs::Permissions::from_mode(SECRET_FILE_MODE))
        .map_err(io_err(&target))?;
    f.write_all(&data).map_err(io_err(&target))?;
    f.sync_all().map_err(io_err(&target))?;
    Ok(Some(target))
}

// ───────────────────────── Llaveros ─────────────────────────

/// Número máximo de claves de sesión que se conservan tras rotar (la nueva + 2 anteriores).
pub const MAX_SESSION_KEYS: usize = 3;

/// Siguiente kid con el prefijo dado: `s1,s3` → `s4`.
pub fn next_kid(ring: &[(String, String)], prefix: &str) -> String {
    let max = ring
        .iter()
        .filter_map(|(k, _)| k.strip_prefix(prefix)?.parse::<u64>().ok())
        .max()
        .unwrap_or(0);
    format!("{prefix}{}", max + 1)
}

pub fn render_keyring(ring: &[(String, String)]) -> String {
    ring.iter()
        .map(|(k, v)| format!("{k}:{v}"))
        .collect::<Vec<_>>()
        .join(",")
}

/// Agrega `new_secret` como clave activa. `keep` limita cuántas claves quedan en total
/// (`None` = todas). Con `replace_all`, solo queda la nueva.
/// Devuelve `(llavero_nuevo, kid_nuevo)`.
pub fn rotate_keyring(
    existing: Option<&str>,
    prefix: &str,
    new_secret: &str,
    keep: Option<usize>,
    replace_all: bool,
) -> Result<(String, String), SecretsFileError> {
    let mut ring = match existing.filter(|s| !s.trim().is_empty()) {
        Some(raw) => parse_keyring(raw).map_err(|e| SecretsFileError::Keyring(e.to_string()))?,
        None => Vec::new(),
    };
    let kid = next_kid(&ring, prefix);
    if replace_all {
        ring.clear();
    }
    ring.insert(0, (kid.clone(), new_secret.to_string()));
    if let Some(k) = keep {
        ring.truncate(k.max(1));
    }
    Ok((render_keyring(&ring), kid))
}

/// Deja solo la clave activa (la primera) del llavero.
pub fn keep_only_active(raw: &str) -> Result<(String, Vec<String>), SecretsFileError> {
    let ring = parse_keyring(raw).map_err(|e| SecretsFileError::Keyring(e.to_string()))?;
    let removed = ring.iter().skip(1).map(|(k, _)| k.clone()).collect();
    Ok((render_keyring(&ring[..1]), removed))
}

/// Oculta un secreto: `••••<últimos 4>` (o solo `••••` si es corto).
pub fn mask(value: &str) -> String {
    let n = value.chars().count();
    if n < 12 {
        return "••••".into();
    }
    let tail: String = value.chars().skip(n - 4).collect();
    format!("••••{tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_replaces_in_place_and_keeps_comments() {
        let mut f = SecretsFile::parse("# cabecera\nKIMEKU_A=1\n\nexport KIMEKU_B=2\nKIMEKU_A=3");
        f.set("KIMEKU_A", "nuevo").unwrap();
        f.set("KIMEKU_B", "x").unwrap();
        f.set("KIMEKU_C", "c").unwrap();
        assert_eq!(
            f.render(),
            "# cabecera\nKIMEKU_A=nuevo\n\nKIMEKU_B=x\nKIMEKU_C=c\n"
        );
        assert_eq!(f.get("KIMEKU_A").as_deref(), Some("nuevo"));
        assert!(f.remove("KIMEKU_C"));
        assert!(!f.contains("KIMEKU_C"));
        assert!(!f.remove("KIMEKU_C"));
    }

    #[test]
    fn set_rejects_dangerous_values() {
        let mut f = SecretsFile::default();
        assert!(f.set("KIMEKU_A", "a b").is_err());
        assert!(f.set("KIMEKU_A", "a\nKIMEKU_B=x").is_err());
        assert!(f.set("KIMEKU_A", "a\"").is_err());
        assert!(f.set("kimeku_a", "x").is_err());
        assert!(f.set("KIMEKU_A", "").is_err());
        assert!(f.set("KIMEKU_A", "abc+/=:,").is_ok());
    }

    #[test]
    fn atomic_write_and_backup_are_0600() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("secrets.env");
        let mut f = SecretsFile::default();
        f.set("KIMEKU_X", "1").unwrap();
        f.write_atomic(&p).unwrap();
        let mode = fs::metadata(&p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        assert!(check_permissions(&p).unwrap());
        let b = backup(&p).unwrap().unwrap();
        assert_eq!(
            fs::metadata(&b).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(b.to_string_lossy().contains("secrets.env.bak-"));
        // segunda copia en el mismo segundo: nombre distinto
        let b2 = backup(&p).unwrap().unwrap();
        assert_ne!(b, b2);
        assert_eq!(SecretsFile::load(&p).unwrap().get("KIMEKU_X").unwrap(), "1");
        // sin temporales sueltos
        let leftovers = fs::read_dir(dir.path())
            .unwrap()
            .filter(|e| {
                e.as_ref()
                    .unwrap()
                    .file_name()
                    .to_string_lossy()
                    .contains(".tmp-")
            })
            .count();
        assert_eq!(leftovers, 0);
    }

    #[test]
    fn insecure_permissions_are_rejected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("secrets.env");
        fs::write(&p, "KIMEKU_X=1\n").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            check_permissions(&p),
            Err(SecretsFileError::InsecurePermissions { .. })
        ));
        assert!(SecretsFile::load(&p).is_err());
        fs::set_permissions(&p, fs::Permissions::from_mode(0o640)).unwrap();
        assert!(check_permissions(&p).is_err());
        fs::set_permissions(&p, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(check_permissions(&p).unwrap());
        assert!(!check_permissions(&dir.path().join("no-existe")).unwrap());
    }

    #[test]
    fn session_rotation_keeps_grace_keys() {
        let (r, kid) = rotate_keyring(None, "s", "A", Some(3), false).unwrap();
        assert_eq!((r.as_str(), kid.as_str()), ("s1:A", "s1"));
        let (r, _) = rotate_keyring(Some(&r), "s", "B", Some(3), false).unwrap();
        let (r, _) = rotate_keyring(Some(&r), "s", "C", Some(3), false).unwrap();
        let (r, kid) = rotate_keyring(Some(&r), "s", "D", Some(3), false).unwrap();
        assert_eq!(kid, "s4");
        assert_eq!(r, "s4:D,s3:C,s2:B");
        let (r, kid) = rotate_keyring(Some(&r), "s", "E", Some(3), true).unwrap();
        assert_eq!((r.as_str(), kid.as_str()), ("s5:E", "s5"));
    }

    #[test]
    fn encryption_rotation_keeps_all_until_reencrypt() {
        let (r, kid) = rotate_keyring(Some("e1:AAA,e2:BBB"), "e", "CCC", None, false).unwrap();
        assert_eq!(kid, "e3");
        assert_eq!(r, "e3:CCC,e1:AAA,e2:BBB");
        let (only, removed) = keep_only_active(&r).unwrap();
        assert_eq!(only, "e3:CCC");
        assert_eq!(removed, vec!["e1".to_string(), "e2".to_string()]);
        assert!(rotate_keyring(Some("e1:A,e1:B"), "e", "C", None, false).is_err());
    }

    #[test]
    fn mask_hides_values() {
        assert_eq!(mask("corto"), "••••");
        assert_eq!(mask("0123456789abcdef"), "••••cdef");
    }
}
