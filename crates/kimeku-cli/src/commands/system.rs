//! Chequeos del sistema: plataforma, directorios, puerto, espacio en disco.

use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::time::Duration;

use anyhow::bail;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

/// Kimeku solo se soporta en Linux por ahora.
pub fn is_linux() -> bool {
    cfg!(target_os = "linux")
}

/// Falla con un mensaje claro si no estamos en Linux.
pub fn require_linux(command: &str) -> anyhow::Result<()> {
    if !is_linux() {
        bail!(
            "`{command}` solo está soportado en Linux (Ubuntu es la plataforma principal). \
             Sistema detectado: {}",
            std::env::consts::OS
        );
    }
    Ok(())
}

/// Crea el directorio (y sus padres) con permisos 0750 si no existe. Devuelve si lo creó.
pub fn ensure_dir(p: &Path) -> std::io::Result<bool> {
    if p.is_dir() {
        return Ok(false);
    }
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o750)
        .create(p)?;
    Ok(true)
}

/// Comprueba que se pueda escribir en el directorio creando y borrando un archivo.
pub fn check_writable(dir: &Path) -> Result<(), String> {
    if !dir.is_dir() {
        return Err(format!("{} no existe o no es un directorio", dir.display()));
    }
    let mut r = [0u8; 6];
    kimeku_core::crypto::fill_random(&mut r);
    let probe = dir.join(format!(".kimeku-write-test-{}", hex::encode(r)));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            Ok(())
        }
        Err(e) => Err(format!("no se puede escribir en {}: {e}", dir.display())),
    }
}

/// Espacio libre (MB) en el sistema de archivos de `p`.
pub fn free_disk_mb(p: &Path) -> Option<u64> {
    let st = nix::sys::statvfs::statvfs(p).ok()?;
    #[allow(clippy::unnecessary_cast)]
    let bytes = st.blocks_available() as u64 * st.fragment_size() as u64;
    Some(bytes / (1024 * 1024))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PortStatus {
    Free,
    /// Ocupado por un Kimeku en marcha (versión).
    Kimeku(String),
    /// Ocupado por otro programa.
    Busy,
    Error(String),
}

/// ¿Se puede escuchar en `host:port`? Si está ocupado, intenta ver si es Kimeku.
pub async fn port_status(host: &str, port: u16) -> PortStatus {
    let addr = format!("{host}:{port}");
    match tokio::net::TcpListener::bind(&addr).await {
        Ok(l) => {
            drop(l);
            PortStatus::Free
        }
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => match probe_kimeku(host, port).await
        {
            Some(v) => PortStatus::Kimeku(v),
            None => PortStatus::Busy,
        },
        Err(e) => PortStatus::Error(e.to_string()),
    }
}

/// `GET /api/healthz` mínimo; devuelve la versión si responde un Kimeku.
pub async fn probe_kimeku(host: &str, port: u16) -> Option<String> {
    let connect_host = match host {
        "0.0.0.0" => "127.0.0.1",
        "::" | "[::]" => "::1",
        h => h,
    };
    let fut = async {
        let mut s = tokio::net::TcpStream::connect((connect_host, port))
            .await
            .ok()?;
        s.write_all(
            format!(
                "GET /api/healthz HTTP/1.0\r\nHost: {connect_host}\r\nUser-Agent: kimeku-cli\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .ok()?;
        let mut buf = Vec::new();
        s.take(16 * 1024).read_to_end(&mut buf).await.ok()?;
        let text = String::from_utf8_lossy(&buf);
        let body = text.split_once("\r\n\r\n")?.1;
        let v: serde_json::Value = serde_json::from_str(body.trim()).ok()?;
        (v.get("status")?.as_str()? == "ok")
            .then(|| v.get("version")?.as_str().map(str::to_string))
            .flatten()
    };
    tokio::time::timeout(Duration::from_secs(3), fut)
        .await
        .ok()
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writable_dir_checks() {
        let d = tempfile::tempdir().unwrap();
        assert!(check_writable(d.path()).is_ok());
        assert!(check_writable(&d.path().join("no")).is_err());
        let sub = d.path().join("a/b");
        assert!(ensure_dir(&sub).unwrap());
        assert!(!ensure_dir(&sub).unwrap());
        assert!(free_disk_mb(d.path()).is_some());
    }

    #[tokio::test]
    async fn busy_port_is_detected() {
        let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = l.local_addr().unwrap().port();
        assert_eq!(port_status("127.0.0.1", port).await, PortStatus::Busy);
        drop(l);
        assert_eq!(port_status("127.0.0.1", port).await, PortStatus::Free);
    }
}
