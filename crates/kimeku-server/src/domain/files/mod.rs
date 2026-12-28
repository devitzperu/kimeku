//! Archivos: detección de tipo, nombres seguros, rutas de almacenamiento y
//! resolución del recurso padre para autorizar descargas.

pub mod detect;
pub mod ownership;

use std::path::{Path, PathBuf};

/// Longitud máxima (en caracteres) del nombre original guardado.
pub const MAX_NAME_CHARS: usize = 200;

/// Directorio raíz de los archivos guardados.
pub fn files_root(data_dir: &Path) -> PathBuf {
    data_dir.join("files")
}

/// Directorio de subidas en curso.
pub fn tmp_root(data_dir: &Path) -> PathBuf {
    data_dir.join("tmp")
}

/// Limpia el nombre que manda el navegador: sin separadores de ruta, caracteres de
/// control ni de dirección bidi; recortado a [`MAX_NAME_CHARS`]. Solo se usa para
/// mostrarlo y como nombre de descarga, nunca para construir rutas.
pub fn sanitize_name(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' => '_',
            c => c,
        })
        .filter(|c| {
            !c.is_control()
                && !matches!(*c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
        })
        .collect();
    let trimmed = cleaned.trim().trim_start_matches('.').trim();
    let name: String = trimmed.chars().take(MAX_NAME_CHARS).collect();
    if name.is_empty() {
        "archivo".to_owned()
    } else {
        name
    }
}

/// Codifica `s` según RFC 5987 (`attr-char` sin escapar, el resto en %XX de UTF-8).
pub fn rfc5987(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"!#$&+-.^_`|~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Valor de `Content-Disposition` (con nombre ASCII de respaldo y `filename*`).
pub fn content_disposition(inline: bool, name: &str) -> String {
    let ascii: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ') {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if inline { "inline" } else { "attachment" },
        ascii,
        rfc5987(name)
    )
}

/// Comprueba que una clave de almacenamiento tenga la forma generada por el servidor:
/// `AAAA/MM/<uuid>`. Defensa en profundidad antes de tocar el disco.
pub fn valid_storage_key(key: &str) -> bool {
    let mut parts = key.split('/');
    let (Some(y), Some(m), Some(name), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    y.len() == 4
        && y.bytes().all(|b| b.is_ascii_digit())
        && m.len() == 2
        && m.bytes().all(|b| b.is_ascii_digit())
        && uuid::Uuid::parse_str(name).is_ok_and(|u| u.hyphenated().to_string() == name)
}

/// Nueva clave `AAAA/MM/<uuid>` (fecha UTC actual).
pub fn new_storage_key() -> String {
    let now = jiff::Timestamp::now().to_zoned_datetime(jiff::tz::TimeZone::UTC);
    format!(
        "{:04}/{:02}/{}",
        now.year(),
        now.month(),
        uuid::Uuid::now_v7().hyphenated()
    )
}

/// Borra `files/<key>` si la clave es válida y es un archivo regular (nunca sigue
/// enlaces simbólicos). Devuelve `true` si se borró.
pub async fn remove_stored(data_dir: &Path, key: &str) -> bool {
    if !valid_storage_key(key) {
        tracing::warn!(key, "clave de almacenamiento no válida: no se borra");
        return false;
    }
    let path = files_root(data_dir).join(key);
    match tokio::fs::symlink_metadata(&path).await {
        Ok(m) if m.file_type().is_file() => tokio::fs::remove_file(&path).await.is_ok(),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize() {
        assert_eq!(sanitize_name("../../etc/passwd"), "_.._etc_passwd");
        assert_eq!(sanitize_name("a\u{202e}gpj.exe"), "agpj.exe");
        assert_eq!(sanitize_name("a\r\nb\0.txt"), "ab.txt");
        assert_eq!(sanitize_name("  "), "archivo");
        assert_eq!(sanitize_name(&"x".repeat(500)).chars().count(), 200);
        assert_eq!(sanitize_name(".htaccess"), "htaccess");
    }

    #[test]
    fn disposition() {
        assert_eq!(rfc5987("a b/ñ.txt"), "a%20b%2F%C3%B1.txt");
        let cd = content_disposition(false, "x\"; y.svg");
        assert!(
            cd.starts_with("attachment; filename=\"x__ y.svg\"; filename*=UTF-8''x%22%3B%20y.svg")
        );
    }

    #[test]
    fn storage_keys() {
        let k = new_storage_key();
        assert!(valid_storage_key(&k), "{k}");
        assert!(!valid_storage_key("2026/12/../../etc"));
        assert!(!valid_storage_key("2026/12/x/y"));
        assert!(!valid_storage_key(
            "/2026/12/0190c7a0-0000-7000-8000-000000000000"
        ));
    }
}
