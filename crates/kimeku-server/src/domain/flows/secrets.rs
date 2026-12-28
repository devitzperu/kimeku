//! Valores de cabeceras de los nodos `http_request` (pueden llevar secretos: `Authorization`,
//! claves de API...).
//!
//! **Almacenamiento**: dentro de `data.headers` del nodo, cada valor no vacío se guarda
//! cifrado con el llavero (`state.keyring`) como objeto `{"enc": "enc:v2:<kid>:..."}`, tanto en
//! `flow_definitions` como en las instantáneas de `flow_versions` (que se copian de la
//! definición). El motor descifra al ejecutar. Las definiciones antiguas con valores en texto
//! plano siguen funcionando y se cifran al siguiente guardado o restauración.
//!
//! **Respuestas de la API**: todo valor no vacío (cifrado o plano antiguo) se sustituye por
//! [`REDACTED`] y el nodo lleva `secretHeaders` con los nombres de esas cabeceras. Nunca se
//! devuelve el texto cifrado.
//!
//! **Guardado**: un valor igual a [`REDACTED`] significa "conservar el valor guardado" de la
//! misma cabecera en el mismo nodo (por id). No se aceptan valores ya cifrados desde el
//! cliente (evita reutilizar el cifrado de otro flow para que el motor lo descifre).

use std::collections::HashMap;

use kimeku_core::crypto::Keyring;
use serde_json::{Map, Value};

use super::graph::{EncryptedValue, Graph, HeaderValue, NodeKind};
use crate::AppError;

/// Marcador de un valor oculto.
pub const REDACTED: &str = "••••••";

/// Valores guardados por `(id de nodo, nombre de cabecera en minúsculas)`.
type Stored = HashMap<(String, String), Value>;

fn stored_headers(nodes: &Value) -> Stored {
    let mut out = HashMap::new();
    for n in nodes.as_array().into_iter().flatten() {
        if n.get("type").and_then(Value::as_str) != Some("http_request") {
            continue;
        }
        let Some(id) = n.get("id").and_then(Value::as_str) else {
            continue;
        };
        if let Some(Value::Object(h)) = n.get("data").and_then(|d| d.get("headers")) {
            for (k, v) in h {
                out.insert((id.to_string(), k.to_ascii_lowercase()), v.clone());
            }
        }
    }
    out
}

/// Prepara un grafo enviado por el cliente para guardarlo: cifra los valores nuevos y
/// resuelve [`REDACTED`] contra `existing` (nodos guardados, si los hay).
pub fn seal_from_client(
    keyring: &Keyring,
    g: &mut Graph,
    existing: Option<&Value>,
) -> Result<(), AppError> {
    let stored = existing.map(stored_headers).unwrap_or_default();
    for node in &mut g.nodes {
        let NodeKind::HttpRequest(d) = &mut node.kind else {
            continue;
        };
        for (name, value) in d.headers.iter_mut() {
            let key = (node.id.clone(), name.to_ascii_lowercase());
            let prev = stored.get(&key);
            match value {
                HeaderValue::Encrypted(_) => {
                    return Err(AppError::bad_request(format!(
                        "nodo {}: la cabecera {name} no admite valores cifrados",
                        node.id
                    )));
                }
                HeaderValue::Plain(v) if v == REDACTED => {
                    *value = match prev {
                        Some(Value::String(s)) if !s.is_empty() && s != REDACTED => {
                            encrypt(keyring, s)?
                        }
                        Some(Value::Object(o)) => match o.get("enc").and_then(Value::as_str) {
                            Some(enc) => HeaderValue::Encrypted(EncryptedValue {
                                enc: enc.to_string(),
                            }),
                            None => return Err(no_stored(&node.id, name)),
                        },
                        _ => return Err(no_stored(&node.id, name)),
                    };
                }
                HeaderValue::Plain(v) if v.is_empty() => {}
                HeaderValue::Plain(v) => {
                    // Mismo valor que el guardado: se conserva el cifrado (sin cambios en el diff).
                    let same = match prev {
                        Some(Value::Object(o)) => o
                            .get("enc")
                            .and_then(Value::as_str)
                            .filter(|enc| {
                                keyring.decrypt(enc).is_ok_and(|p| p.as_str() == v.as_str())
                            })
                            .map(str::to_string),
                        _ => None,
                    };
                    *value = match same {
                        Some(enc) => HeaderValue::Encrypted(EncryptedValue { enc }),
                        None => encrypt(keyring, v)?,
                    };
                }
            }
        }
    }
    Ok(())
}

/// Cifra los valores en texto plano que queden (definiciones o versiones antiguas al
/// restaurarlas).
pub fn seal_plain(keyring: &Keyring, g: &mut Graph) -> Result<(), AppError> {
    for node in &mut g.nodes {
        let NodeKind::HttpRequest(d) = &mut node.kind else {
            continue;
        };
        for value in d.headers.values_mut() {
            if let HeaderValue::Plain(v) = value
                && !v.is_empty()
            {
                *value = encrypt(keyring, v)?;
            }
        }
    }
    Ok(())
}

/// Igual que [`seal_plain`] sobre el JSON guardado de los nodos (sin validar el grafo).
pub fn seal_plain_json(keyring: &Keyring, nodes: &Value) -> Result<Value, AppError> {
    let mut out = nodes.clone();
    for n in out.as_array_mut().into_iter().flatten() {
        if n.get("type").and_then(Value::as_str) != Some("http_request") {
            continue;
        }
        if let Some(Value::Object(h)) = n.get_mut("data").and_then(|d| d.get_mut("headers")) {
            for v in h.values_mut() {
                if let Value::String(s) = v
                    && !s.is_empty()
                {
                    let enc = keyring.encrypt(s).map_err(|e| {
                        AppError::Internal(anyhow::anyhow!("cifrado de cabecera: {e}"))
                    })?;
                    *v = serde_json::json!({ "enc": enc });
                }
            }
        }
    }
    Ok(out)
}

fn no_stored(node: &str, name: &str) -> AppError {
    AppError::bad_request(format!(
        "nodo {node}: la cabecera {name} no tiene un valor guardado; escríbelo de nuevo"
    ))
}

fn encrypt(keyring: &Keyring, v: &str) -> Result<HeaderValue, AppError> {
    let enc = keyring
        .encrypt(v)
        .map_err(|e| AppError::Internal(anyhow::anyhow!("cifrado de cabecera: {e}")))?;
    Ok(HeaderValue::Encrypted(EncryptedValue { enc }))
}

/// Valor de una cabecera para enviarla (descifra si hace falta).
pub fn reveal(keyring: &Keyring, v: &HeaderValue) -> Result<String, String> {
    match v {
        HeaderValue::Plain(s) => Ok(s.clone()),
        HeaderValue::Encrypted(e) => keyring
            .decrypt(&e.enc)
            .map(|p| p.as_str().to_string())
            .map_err(|_| "no se pudo descifrar una cabecera".to_string()),
    }
}

/// Oculta los valores de cabeceras de un arreglo de nodos (JSON guardado) para responder.
/// Funciona con valores cifrados y con texto plano antiguo.
pub fn redact_nodes(nodes: &Value) -> Value {
    let mut out = nodes.clone();
    if let Value::Array(list) = &mut out {
        for n in list {
            redact_node(n);
        }
    }
    out
}

fn redact_node(n: &mut Value) {
    if n.get("type").and_then(Value::as_str) != Some("http_request") {
        return;
    }
    let Some(Value::Object(data)) = n.get_mut("data") else {
        return;
    };
    let mut secret = Vec::new();
    if let Some(Value::Object(h)) = data.get_mut("headers") {
        for (k, v) in h.iter_mut() {
            let empty = matches!(v, Value::String(s) if s.is_empty());
            if !empty {
                *v = Value::String(REDACTED.into());
                secret.push(Value::String(k.clone()));
            }
        }
    }
    data.remove("secretHeaders");
    if !secret.is_empty() {
        data.insert("secretHeaders".into(), Value::Array(secret));
    }
}

/// Igual que [`redact_nodes`] para un objeto de nodo suelto (diffs).
pub fn redact_node_value(n: &Value) -> Value {
    let mut out = n.clone();
    redact_node(&mut out);
    out
}

/// Cabeceras de respuesta que se conservan en la salida de un nodo `http_request`
/// (el resto, como `Set-Cookie`, puede llevar credenciales del servicio remoto).
pub const SAFE_RESPONSE_HEADERS: &[&str] = &[
    "content-type",
    "content-length",
    "content-language",
    "etag",
    "last-modified",
    "date",
    "retry-after",
];

/// Filtra las cabeceras de respuesta a la lista segura.
pub fn safe_response_headers(headers: &Value) -> Value {
    let Value::Object(h) = headers else {
        return Value::Object(Map::new());
    };
    Value::Object(
        h.iter()
            .filter(|(k, _)| SAFE_RESPONSE_HEADERS.contains(&k.to_ascii_lowercase().as_str()))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn redacts_plain_and_encrypted() {
        let nodes = json!([
            {"id": "a", "type": "http_request", "data": {"headers": {
                "Authorization": "Bearer x", "X-Key": {"enc": "enc:v2:k:abc"}, "X-Empty": ""
            }}},
            {"id": "b", "type": "set", "data": {"values": {"headers": "no"}}}
        ]);
        let r = redact_nodes(&nodes);
        let h = &r[0]["data"]["headers"];
        assert_eq!(h["Authorization"], REDACTED);
        assert_eq!(h["X-Key"], REDACTED);
        assert_eq!(h["X-Empty"], "");
        assert_eq!(
            r[0]["data"]["secretHeaders"],
            json!(["Authorization", "X-Key"])
        );
        assert_eq!(r[1], nodes[1]);
        assert!(!r.to_string().contains("Bearer x"));
        assert!(!r.to_string().contains("enc:v2"));
    }

    #[test]
    fn response_headers_allowlist() {
        let h = json!({"content-type": "a", "set-cookie": "s=1", "www-authenticate": "x"});
        assert_eq!(safe_response_headers(&h), json!({"content-type": "a"}));
    }
}
