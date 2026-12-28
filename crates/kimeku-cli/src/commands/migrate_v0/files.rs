//! Archivos adjuntos de la v0: la v0 guardaba en `Attachment.path` un texto libre
//! (normalmente `/api/files/AAAA-MM/<nombre>`, relativo a su `UPLOAD_DIR`).
//!
//! Reglas de seguridad al leerlos:
//! - Solo rutas relativas dentro de `--uploads-dir`, con componentes `[A-Za-z0-9_.-]`
//!   (sin `.`/`..`); el prefijo `/api/files/` o `uploads/` se quita.
//! - Ningún componente puede ser un enlace simbólico; el archivo final se abre con
//!   `O_NOFOLLOW` y debe ser un archivo regular (se comprueba sobre el descriptor abierto).
//! - El tipo se detecta por contenido con las mismas reglas que las subidas del servidor
//!   (`kimeku_server::domain::files::detect`).

use std::fs::File;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path};

use kimeku_server::domain::files::detect::{self, Detection, TextSniffer};
use sha2::{Digest, Sha256};

/// Motivo por el que un adjunto no se importa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skip {
    /// La ruta no tiene la forma esperada o sale de `--uploads-dir`.
    BadPath,
    /// El archivo no existe (o no es un archivo regular).
    Missing,
    /// Algún componente es un enlace simbólico.
    Symlink,
    /// Tipo no permitido por la lista del servidor.
    NotAllowed,
    /// Supera el tamaño máximo configurado.
    TooLarge,
    /// Archivo vacío.
    Empty,
    /// Error de lectura.
    Io(String),
}

impl std::fmt::Display for Skip {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Skip::BadPath => write!(f, "ruta no válida o fuera de --uploads-dir"),
            Skip::Missing => write!(f, "no existe"),
            Skip::Symlink => write!(f, "es (o pasa por) un enlace simbólico"),
            Skip::NotAllowed => write!(f, "tipo de archivo no permitido"),
            Skip::TooLarge => write!(f, "supera el tamaño máximo"),
            Skip::Empty => write!(f, "está vacío"),
            Skip::Io(e) => write!(f, "error de lectura: {e}"),
        }
    }
}

/// Archivo leído y validado.
#[derive(Debug, Clone)]
pub struct Inspected {
    pub size: u64,
    pub sha256: [u8; 32],
    pub mime: &'static str,
}

/// Convierte el `path` de la v0 en componentes relativos seguros.
pub fn relative_components(v0_path: &str) -> Option<Vec<String>> {
    let p = v0_path.trim();
    let p = p
        .strip_prefix("/api/files/")
        .or_else(|| p.strip_prefix("api/files/"))
        .or_else(|| p.strip_prefix("./uploads/"))
        .or_else(|| p.strip_prefix("uploads/"))
        .unwrap_or(p);
    // Sin consulta ni fragmento (no deberían existir, pero son texto libre).
    let p = p.split(['?', '#']).next().unwrap_or("");
    if p.is_empty() || p.starts_with('/') || p.contains('\\') {
        return None;
    }
    let mut out = Vec::new();
    for c in Path::new(p).components() {
        match c {
            Component::Normal(s) => {
                let s = s.to_str()?;
                if s.is_empty()
                    || s == "."
                    || s == ".."
                    || !s
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
                {
                    return None;
                }
                out.push(s.to_owned());
            }
            _ => return None,
        }
    }
    if out.is_empty() || out.len() > 8 {
        return None;
    }
    Some(out)
}

/// Resuelve y valida el archivo de la v0 dentro de `root` (ya canonicalizado), sin seguir
/// enlaces simbólicos. Devuelve el archivo abierto.
fn open_safe(root: &Path, v0_path: &str) -> Result<File, Skip> {
    let comps = relative_components(v0_path).ok_or(Skip::BadPath)?;
    let mut path = root.to_path_buf();
    let last = comps.len() - 1;
    for (i, c) in comps.iter().enumerate() {
        path.push(c);
        let meta = match std::fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Skip::Missing),
            Err(e) => return Err(Skip::Io(e.kind().to_string())),
        };
        if meta.file_type().is_symlink() {
            return Err(Skip::Symlink);
        }
        if i < last && !meta.is_dir() {
            return Err(Skip::Missing);
        }
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(&path)
        .map_err(|e| match e.raw_os_error() {
            Some(nix::libc::ELOOP) => Skip::Symlink,
            _ if e.kind() == std::io::ErrorKind::NotFound => Skip::Missing,
            _ => Skip::Io(e.kind().to_string()),
        })?;
    let meta = file
        .metadata()
        .map_err(|e| Skip::Io(e.kind().to_string()))?;
    if !meta.is_file() {
        return Err(Skip::Missing);
    }
    // Defensa en profundidad: la ruta real sigue dentro de la raíz.
    match std::fs::canonicalize(&path) {
        Ok(real) if real.starts_with(root) => {}
        _ => return Err(Skip::BadPath),
    }
    Ok(file)
}

/// Lee el archivo, calcula su SHA-256 y detecta su tipo. Si `copy_to` se indica, copia el
/// contenido a esa ruta (que no debe existir; se crea con permisos 0600).
pub fn inspect(
    root: &Path,
    v0_path: &str,
    original_name: &str,
    max_bytes: u64,
    copy_to: Option<&Path>,
) -> Result<Inspected, Skip> {
    let mut file = open_safe(root, v0_path)?;
    let len = file.metadata().map(|m| m.len()).unwrap_or(0);
    if len > max_bytes {
        return Err(Skip::TooLarge);
    }
    let mut out = match copy_to {
        Some(dest) => {
            if let Some(parent) = dest.parent() {
                std::fs::create_dir_all(parent).map_err(|e| Skip::Io(e.to_string()))?;
            }
            Some(
                std::fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(dest)
                    .map_err(|e| Skip::Io(e.to_string()))?,
            )
        }
        None => None,
    };
    let res = (|| {
        let mut hasher = Sha256::new();
        let mut sniffer = TextSniffer::default();
        let mut head: Vec<u8> = Vec::with_capacity(detect::HEAD_LEN);
        let mut size: u64 = 0;
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = file
                .read(&mut buf)
                .map_err(|e| Skip::Io(e.kind().to_string()))?;
            if n == 0 {
                break;
            }
            let chunk = &buf[..n];
            size += n as u64;
            if size > max_bytes {
                return Err(Skip::TooLarge);
            }
            if head.len() < detect::HEAD_LEN {
                let take = (detect::HEAD_LEN - head.len()).min(n);
                head.extend_from_slice(&chunk[..take]);
            }
            hasher.update(chunk);
            sniffer.feed(chunk);
            if let Some(o) = out.as_mut() {
                o.write_all(chunk).map_err(|e| Skip::Io(e.to_string()))?;
            }
        }
        if size == 0 {
            return Err(Skip::Empty);
        }
        let Detection::Allowed(ftype) = detect::detect(&head, sniffer.finish(), original_name)
        else {
            return Err(Skip::NotAllowed);
        };
        if let Some(o) = out.as_mut() {
            o.sync_all().map_err(|e| Skip::Io(e.to_string()))?;
        }
        Ok(Inspected {
            size,
            sha256: hasher.finalize().into(),
            mime: ftype.mime(),
        })
    })();
    if res.is_err()
        && let Some(dest) = copy_to
    {
        drop(out);
        let _ = std::fs::remove_file(dest);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn components() {
        assert_eq!(
            relative_components("/api/files/2026-01/123-ab-doc.pdf"),
            Some(vec!["2026-01".into(), "123-ab-doc.pdf".into()])
        );
        assert_eq!(
            relative_components("uploads/2026-01/a.txt"),
            Some(vec!["2026-01".into(), "a.txt".into()])
        );
        assert_eq!(relative_components("/api/files/../etc/passwd"), None);
        assert_eq!(relative_components("/etc/passwd"), None);
        assert_eq!(
            relative_components("a/./b"),
            Some(vec!["a".into(), "b".into()])
        );
        assert_eq!(relative_components("a/b c.txt"), None);
        assert_eq!(relative_components(""), None);
        assert_eq!(relative_components("https://x.y/z"), None);
    }

    #[test]
    fn inspect_rules() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        std::fs::create_dir_all(root.join("2026-01")).unwrap();
        std::fs::write(root.join("2026-01/nota.md"), "# hola\n").unwrap();
        std::fs::write(root.join("2026-01/x.exe"), b"MZ\x90\x00\x03\x00\x00\x00").unwrap();
        std::fs::write(root.join("2026-01/vacio.txt"), b"").unwrap();
        let secret = tempfile::NamedTempFile::new().unwrap();
        std::os::unix::fs::symlink(secret.path(), root.join("2026-01/link.txt")).unwrap();
        std::os::unix::fs::symlink(root.join("2026-01"), root.join("dirlink")).unwrap();

        let ok = inspect(&root, "/api/files/2026-01/nota.md", "nota.md", 1024, None).unwrap();
        assert_eq!(ok.mime, "text/markdown");
        assert_eq!(ok.size, 7);
        assert_eq!(
            inspect(&root, "/api/files/2026-01/x.exe", "x.exe", 1024, None).unwrap_err(),
            Skip::NotAllowed
        );
        assert_eq!(
            inspect(&root, "/api/files/2026-01/vacio.txt", "v.txt", 1024, None).unwrap_err(),
            Skip::Empty
        );
        assert_eq!(
            inspect(&root, "/api/files/2026-01/nota.md", "nota.md", 3, None).unwrap_err(),
            Skip::TooLarge
        );
        assert_eq!(
            inspect(&root, "/api/files/2026-01/link.txt", "l.txt", 1024, None).unwrap_err(),
            Skip::Symlink
        );
        assert_eq!(
            inspect(&root, "/api/files/dirlink/nota.md", "nota.md", 1024, None).unwrap_err(),
            Skip::Symlink
        );
        assert_eq!(
            inspect(&root, "/api/files/2026-01/no.txt", "n.txt", 1024, None).unwrap_err(),
            Skip::Missing
        );
        assert_eq!(
            inspect(&root, "../../etc/passwd", "p", 1024, None).unwrap_err(),
            Skip::BadPath
        );

        // Copia: contenido idéntico, 0600; si se rechaza, no queda nada.
        let dest = root.join("out/copia");
        inspect(
            &root,
            "/api/files/2026-01/nota.md",
            "nota.md",
            1024,
            Some(&dest),
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), "# hola\n");
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&dest).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let dest2 = root.join("out/copia2");
        assert!(
            inspect(
                &root,
                "/api/files/2026-01/x.exe",
                "x.exe",
                1024,
                Some(&dest2)
            )
            .is_err()
        );
        assert!(!dest2.exists());
    }
}
