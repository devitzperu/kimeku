//! Peticiones HTTP salientes de los nodos `http_request`, con protección SSRF.
//!
//! - Solo `http` y `https`, sin usuario/contraseña en la URL.
//! - El DNS se resuelve aquí; si **alguna** dirección es privada/reservada se rechaza.
//!   Bloqueado: loopback, privadas (RFC 1918, ULA `fc00::/7`), link-local (incluye los
//!   metadatos `169.254.169.254`), CGNAT `100.64.0.0/10` (incluye `100.100.100.200`),
//!   multicast, no especificadas, broadcast, documentación, benchmarking, reservadas,
//!   y direcciones IPv4 embebidas en IPv6 (mapeadas, compatibles, NAT64, 6to4) que lo sean.
//! - La conexión se hace a la IP ya validada (`resolve_to_addrs`), así un segundo DNS
//!   (rebinding) no cambia el destino.
//! - Sin redirecciones (una redirección devuelve su 3xx como respuesta) y sin proxy.
//! - Timeout máximo 30 s y respuesta máxima 1 MiB.
//!
//! La única forma de permitir loopback (tests con un servidor local) es
//! [`HttpPolicy::allow_loopback_for_tests`], que solo existe con la feature `test-support`.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use serde_json::{Map, Value};

/// Tamaño máximo de la respuesta.
pub const MAX_RESPONSE_BYTES: usize = 1024 * 1024;

/// Política de red de los nodos HTTP.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpPolicy {
    allow_loopback: bool,
}

impl Default for HttpPolicy {
    fn default() -> Self {
        Self::strict()
    }
}

impl HttpPolicy {
    /// Política de producción: bloquea todo lo no público.
    pub const fn strict() -> Self {
        Self {
            allow_loopback: false,
        }
    }

    /// Permite **solo** `127.0.0.1`/`::1` (servidor de pruebas local). No existe en builds
    /// sin la feature `test-support`.
    #[cfg(feature = "test-support")]
    pub const fn allow_loopback_for_tests() -> Self {
        Self {
            allow_loopback: true,
        }
    }

    fn permits(&self, ip: IpAddr) -> bool {
        if self.allow_loopback && ip.is_loopback() {
            return true;
        }
        is_public_ip(ip)
    }
}

/// Cabeceras que un flow no puede fijar.
pub fn is_forbidden_header(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(
        n.as_str(),
        "host"
            | "content-length"
            | "transfer-encoding"
            | "connection"
            | "keep-alive"
            | "upgrade"
            | "te"
            | "trailer"
            | "expect"
    ) || n.starts_with("proxy-")
}

fn v4_in(ip: Ipv4Addr, net: [u8; 4], prefix: u32) -> bool {
    let mask = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix)
    };
    (u32::from(ip) & mask) == (u32::from(Ipv4Addr::from(net)) & mask)
}

fn is_public_v4(ip: Ipv4Addr) -> bool {
    const BLOCKED: &[([u8; 4], u32)] = &[
        ([0, 0, 0, 0], 8),       // "esta red" / no especificada
        ([10, 0, 0, 0], 8),      // privada
        ([100, 64, 0, 0], 10),   // CGNAT (incluye metadatos de Alibaba 100.100.100.200)
        ([127, 0, 0, 0], 8),     // loopback
        ([169, 254, 0, 0], 16),  // link-local (metadatos 169.254.169.254)
        ([172, 16, 0, 0], 12),   // privada
        ([192, 0, 0, 0], 24),    // asignaciones IETF
        ([192, 0, 2, 0], 24),    // documentación
        ([192, 88, 99, 0], 24),  // relay 6to4 (obsoleto)
        ([192, 168, 0, 0], 16),  // privada
        ([198, 18, 0, 0], 15),   // benchmarking
        ([198, 51, 100, 0], 24), // documentación
        ([203, 0, 113, 0], 24),  // documentación
        ([224, 0, 0, 0], 4),     // multicast
        ([240, 0, 0, 0], 4),     // reservada + broadcast
    ];
    !BLOCKED.iter().any(|(net, p)| v4_in(ip, *net, *p))
}

fn v6_prefix(ip: Ipv6Addr, net: u128, prefix: u32) -> bool {
    let mask = if prefix == 0 {
        0
    } else {
        u128::MAX << (128 - prefix)
    };
    (u128::from(ip) & mask) == (net & mask)
}

fn is_public_v6(ip: Ipv6Addr) -> bool {
    let bits = u128::from(ip);
    // IPv4 embebida: mapeada (::ffff:a.b.c.d), compatible (::a.b.c.d), NAT64 (64:ff9b::/96)
    if let Some(v4) = ip.to_ipv4_mapped() {
        return is_public_v4(v4);
    }
    if v6_prefix(ip, 0, 96) {
        // ::/96 (incluye :: y ::1)
        return false;
    }
    if v6_prefix(ip, 0x0064_ff9b_0000_0000_0000_0000_0000_0000, 96) {
        let v4 = Ipv4Addr::from((bits & 0xffff_ffff) as u32);
        return is_public_v4(v4);
    }
    if v6_prefix(ip, 0x0064_ff9b_0001_0000_0000_0000_0000_0000, 48) {
        // NAT64 de uso local
        return false;
    }
    // 6to4 (2002::/16): IPv4 en los bits 16..48
    if v6_prefix(ip, 0x2002_0000_0000_0000_0000_0000_0000_0000, 16) {
        let v4 = Ipv4Addr::from(((bits >> 80) & 0xffff_ffff) as u32);
        return is_public_v4(v4);
    }
    const BLOCKED: &[(u128, u32)] = &[
        (0x0000_0000_0000_0000_ffff_0000_0000_0000, 96), // IPv4 traducida (::ffff:0:a.b.c.d, SIIT)
        (0x0100_0000_0000_0000_0000_0000_0000_0000, 64), // descarte
        (0x2001_0000_0000_0000_0000_0000_0000_0000, 23), // IETF (Teredo, ORCHID, ...)
        (0x2001_0db8_0000_0000_0000_0000_0000_0000, 32), // documentación
        (0x3fff_0000_0000_0000_0000_0000_0000_0000, 20), // documentación (RFC 9637)
        (0x5f00_0000_0000_0000_0000_0000_0000_0000, 16), // SRv6
        (0xfc00_0000_0000_0000_0000_0000_0000_0000, 7),  // ULA (incluye fd00:ec2::254)
        (0xfe80_0000_0000_0000_0000_0000_0000_0000, 10), // link-local
        (0xfec0_0000_0000_0000_0000_0000_0000_0000, 10), // site-local (obsoleta)
        (0xff00_0000_0000_0000_0000_0000_0000_0000, 8),  // multicast
    ];
    !BLOCKED.iter().any(|(net, p)| v6_prefix(ip, *net, *p))
}

/// `true` si la IP es pública (se puede conectar a ella desde un flow).
pub fn is_public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_public_v4(v4),
        IpAddr::V6(v6) => is_public_v6(v6),
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SsrfError {
    #[error("URL no válida")]
    InvalidUrl,
    #[error("solo se permiten URLs http o https")]
    Scheme,
    #[error("la URL no puede llevar usuario ni contraseña")]
    Credentials,
    #[error("no se pudo resolver el host")]
    Dns,
    #[error("destino no permitido (dirección privada o reservada)")]
    Blocked,
}

/// Valida la URL y resuelve el host a direcciones permitidas.
pub async fn resolve_target(
    url: &url::Url,
    policy: HttpPolicy,
) -> Result<Vec<SocketAddr>, SsrfError> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(SsrfError::Scheme);
    }
    if !url.username().is_empty() || url.password().is_some() {
        return Err(SsrfError::Credentials);
    }
    let port = url.port_or_known_default().ok_or(SsrfError::InvalidUrl)?;
    let addrs: Vec<SocketAddr> = match url.host().ok_or(SsrfError::InvalidUrl)? {
        url::Host::Ipv4(ip) => vec![SocketAddr::new(IpAddr::V4(ip), port)],
        url::Host::Ipv6(ip) => vec![SocketAddr::new(IpAddr::V6(ip), port)],
        url::Host::Domain(d) => {
            tokio::time::timeout(Duration::from_secs(5), tokio::net::lookup_host((d, port)))
                .await
                .map_err(|_| SsrfError::Dns)?
                .map_err(|_| SsrfError::Dns)?
                .collect()
        }
    };
    if addrs.is_empty() {
        return Err(SsrfError::Dns);
    }
    // Si alguna dirección está bloqueada, se rechaza todo (evita elegir la "buena" al azar).
    if addrs.iter().any(|a| !policy.permits(a.ip())) {
        return Err(SsrfError::Blocked);
    }
    Ok(addrs)
}

/// Petición ya renderizada.
pub struct OutboundRequest {
    pub method: reqwest::Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<Value>,
    pub timeout: Duration,
}

/// Respuesta resumida para el contexto de la ejecución.
#[derive(Debug, Clone)]
pub struct OutboundResponse {
    pub status: u16,
    pub headers: Map<String, Value>,
    pub body: Value,
}

/// Ejecuta la petición con todas las protecciones.
pub async fn send(req: OutboundRequest, policy: HttpPolicy) -> Result<OutboundResponse, String> {
    let url = url::Url::parse(&req.url).map_err(|_| SsrfError::InvalidUrl.to_string())?;
    let addrs = resolve_target(&url, policy)
        .await
        .map_err(|e| e.to_string())?;
    let timeout = req.timeout.min(Duration::from_secs(30));
    let mut builder = reqwest::Client::builder()
        .user_agent(concat!("kimeku-flows/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .timeout(timeout)
        .connect_timeout(timeout.min(Duration::from_secs(10)))
        .pool_max_idle_per_host(0);
    if let Some(url::Host::Domain(d)) = url.host() {
        builder = builder.resolve_to_addrs(d, &addrs);
    }
    let client = builder
        .build()
        .map_err(|_| "no se pudo preparar el cliente HTTP".to_string())?;
    let mut rb = client.request(req.method, url);
    for (k, v) in &req.headers {
        rb = rb.header(k, v);
    }
    if let Some(body) = &req.body {
        rb = rb.json(body);
    }
    let mut resp = rb.send().await.map_err(|e| describe_reqwest(&e))?;
    let status = resp.status().as_u16();
    let mut headers = Map::new();
    for (k, v) in resp.headers() {
        if let Ok(s) = v.to_str()
            && headers.len() < 50
        {
            headers.insert(
                k.as_str().to_string(),
                Value::String(s.chars().take(1024).collect()),
            );
        }
    }
    let is_json = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|ct| ct.contains("json"));
    if resp
        .content_length()
        .is_some_and(|l| l > MAX_RESPONSE_BYTES as u64)
    {
        return Err("la respuesta supera 1 MiB".into());
    }
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| describe_reqwest(&e))? {
        if buf.len() + chunk.len() > MAX_RESPONSE_BYTES {
            return Err("la respuesta supera 1 MiB".into());
        }
        buf.extend_from_slice(&chunk);
    }
    let body = if buf.is_empty() {
        Value::Null
    } else if is_json {
        serde_json::from_slice(&buf)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&buf).into_owned()))
    } else {
        Value::String(String::from_utf8_lossy(&buf).into_owned())
    };
    Ok(OutboundResponse {
        status,
        headers,
        body,
    })
}

fn describe_reqwest(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "tiempo de espera agotado".into()
    } else if e.is_connect() {
        "no se pudo conectar".into()
    } else {
        "error de la petición HTTP".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn blocked(s: &str) -> bool {
        !is_public_ip(s.parse().unwrap())
    }

    #[test]
    fn blocks_private_and_reserved() {
        for ip in [
            "127.0.0.1",
            "127.1.2.3",
            "10.0.0.1",
            "10.255.255.255",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "100.64.0.1",
            "100.100.100.200",
            "0.0.0.0",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fd00::1",
            "fd00:ec2::254",
            "fc00::1",
            "fe80::1",
            "ff02::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:169.254.169.254",
            "::ffff:0:7f00:1",
            "::ffff:0:a9fe:a9fe",
            "::ffff:0:808:808",
            "64:ff9b::a00:1",
            "2002:7f00:1::",
            "2001:db8::1",
        ] {
            assert!(blocked(ip), "{ip} debería estar bloqueada");
        }
        for ip in [
            "8.8.8.8",
            "1.1.1.1",
            "2606:4700:4700::1111",
            "64:ff9b::808:808",
        ] {
            assert!(!blocked(ip), "{ip} debería estar permitida");
        }
    }

    #[tokio::test]
    async fn resolve_rejects_blocked_targets() {
        let p = HttpPolicy::strict();
        for u in [
            "http://127.0.0.1/",
            "http://10.1.2.3:8080/x",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://localhost/",
            "http://localhost.:9999/",
            "http://0x7f000001/",
            "http://2130706433/",
        ] {
            let url = url::Url::parse(u).unwrap();
            let r = resolve_target(&url, p).await;
            assert!(
                matches!(r, Err(SsrfError::Blocked) | Err(SsrfError::Dns)),
                "{u} debería rechazarse: {r:?}"
            );
        }
        let url = url::Url::parse("http://localhost/").unwrap();
        assert!(matches!(
            resolve_target(&url, p).await,
            Err(SsrfError::Blocked)
        ));
        for u in ["ftp://example.com/", "file:///etc/passwd", "gopher://x/"] {
            let url = url::Url::parse(u).unwrap();
            assert!(matches!(
                resolve_target(&url, p).await,
                Err(SsrfError::Scheme)
            ));
        }
        let url = url::Url::parse("http://user:pw@example.com/").unwrap();
        assert!(matches!(
            resolve_target(&url, p).await,
            Err(SsrfError::Credentials)
        ));
    }

    #[tokio::test]
    async fn send_refuses_loopback_in_strict_mode() {
        let r = send(
            OutboundRequest {
                method: reqwest::Method::GET,
                url: "http://127.0.0.1:1/".into(),
                headers: vec![],
                body: None,
                timeout: Duration::from_secs(1),
            },
            HttpPolicy::strict(),
        )
        .await;
        assert!(r.unwrap_err().contains("no permitido"));
    }

    #[test]
    fn forbidden_headers() {
        assert!(is_forbidden_header("Host"));
        assert!(is_forbidden_header("proxy-authorization"));
        assert!(!is_forbidden_header("authorization"));
    }
}
