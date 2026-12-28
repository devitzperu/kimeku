//! Conversión de los flows de la v0 (editor sin motor) al formato de la 0.2.
//!
//! Tipos de nodo de la v0 → 0.2:
//! - `start`, `end`, `delay`, `condition`: mismo tipo, con los datos adaptados.
//! - `manual` → `human_task` (instrucciones, texto del botón; el responsable en texto libre
//!   se añade a las instrucciones).
//! - `http` → `http_request` (cabeceras y cuerpo en JSON; tiempo máximo 1-30 s, reintentos 0-5).
//! - `script` → `note` con el código como texto (la 0.2 no ejecuta código).
//! - `webhook` → `start` si el flow no tiene otro `start`; si lo tiene, `note`. El token del
//!   webhook de la v0 no se migra (se genera uno nuevo desde la 0.2).
//! - `notification` → `note` con canal, destinatarios, asunto y mensaje.
//!
//! Una `condition` de la v0 es una expresión libre (`input.status === 'ok'`). Se convierte si
//! tiene la forma `<camino> <op> <literal>`; si no, el flow no pasará la validación y se
//! importa inactivo para revisarlo a mano.

use serde_json::{Map, Value, json};

use kimeku_server::domain::flows::graph::{
    MAX_DESCRIPTION_LEN, MAX_HTTP_TIMEOUT_SECS, MAX_LABEL_LEN, MAX_RETRIES, MAX_TEXT_LEN,
};

/// Resultado de convertir la definición de un flow.
#[derive(Debug, Clone, PartialEq)]
pub struct Converted {
    pub nodes: Value,
    pub edges: Value,
    pub triggers: Value,
    /// Avisos de la conversión (datos que no tienen equivalente).
    pub notes: Vec<String>,
}

fn s(data: &Map<String, Value>, key: &str) -> Option<String> {
    match data.get(key) {
        Some(Value::String(v)) if !v.trim().is_empty() => Some(v.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    }
}

fn truncate(v: Option<String>, max: usize) -> Option<String> {
    v.map(|t| t.chars().take(max).collect())
}

fn put(m: &mut Map<String, Value>, key: &str, v: Option<String>) {
    if let Some(v) = v {
        m.insert(key.to_owned(), Value::String(v));
    }
}

/// Etiqueta y descripción comunes a todos los nodos.
fn common(data: &Map<String, Value>) -> Map<String, Value> {
    let mut m = Map::new();
    put(&mut m, "label", truncate(s(data, "label"), MAX_LABEL_LEN));
    put(
        &mut m,
        "description",
        truncate(s(data, "description"), MAX_DESCRIPTION_LEN),
    );
    m
}

fn number(data: &Map<String, Value>, key: &str) -> Option<f64> {
    match data.get(key) {
        Some(Value::Number(n)) => n.as_f64(),
        Some(Value::String(v)) => v.trim().parse().ok(),
        _ => None,
    }
}

/// Literal de una expresión: `'texto'`, `"texto"`, número, `true`, `false`, `null`.
fn parse_literal(raw: &str) -> Option<Value> {
    let t = raw.trim();
    if t.len() >= 2
        && ((t.starts_with('\'') && t.ends_with('\'')) || (t.starts_with('"') && t.ends_with('"')))
    {
        return Some(Value::String(t[1..t.len() - 1].to_owned()));
    }
    match t {
        "true" => return Some(Value::Bool(true)),
        "false" => return Some(Value::Bool(false)),
        "null" => return Some(Value::Null),
        _ => {}
    }
    let n: f64 = t.parse().ok()?;
    serde_json::Number::from_f64(n).map(|n| {
        // Enteros sin parte decimal se guardan como enteros.
        if n.as_f64()
            .is_some_and(|f| f.fract() == 0.0 && f.abs() < 9e15)
        {
            Value::from(n.as_f64().unwrap_or_default() as i64)
        } else {
            Value::Number(n)
        }
    })
}

/// `input.status === 'ok'` → `("input.status", "eq", "ok")`.
pub fn parse_expression(expr: &str) -> Option<(String, &'static str, Value)> {
    let e = expr.trim();
    // El orden importa: los operadores largos primero.
    const OPS: &[(&str, &str)] = &[
        ("!==", "ne"),
        ("===", "eq"),
        ("!=", "ne"),
        ("==", "eq"),
        (">", "gt"),
        ("<", "lt"),
    ];
    for (tok, op) in OPS {
        if let Some((l, r)) = e.split_once(tok) {
            let path = l.trim();
            if r.contains(['=', '<', '>', '&', '|']) {
                return None;
            }
            if !kimeku_server::domain::flows::graph::valid_path(path) {
                return None;
            }
            let value = parse_literal(r)?;
            return Some((path.to_owned(), op, value));
        }
    }
    None
}

/// Convierte nodos, aristas y disparadores de la v0.
pub fn convert(nodes: &Value, edges: &Value, triggers: &Value) -> Converted {
    let mut notes = Vec::new();
    let empty = Vec::new();
    let raw_nodes = nodes.as_array().unwrap_or(&empty);
    let has_start = raw_nodes
        .iter()
        .any(|n| n.get("type").and_then(Value::as_str) == Some("start"));
    let mut webhook_as_start = false;
    let mut has_webhook = false;
    let mut condition_labels: Vec<(String, Option<String>, Option<String>)> = Vec::new();

    let mut out_nodes = Vec::with_capacity(raw_nodes.len());
    for n in raw_nodes {
        let id = n
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let old_type = n.get("type").and_then(Value::as_str).unwrap_or("manual");
        let position = n
            .get("position")
            .filter(|p| {
                p.get("x").is_some_and(Value::is_number) && p.get("y").is_some_and(Value::is_number)
            })
            .cloned()
            .unwrap_or_else(|| json!({ "x": 0, "y": 0 }));
        let empty_map = Map::new();
        let data = n
            .get("data")
            .and_then(Value::as_object)
            .unwrap_or(&empty_map);
        let mut d = common(data);
        let new_type = match old_type {
            "start" => "start",
            "end" => {
                if let Some(o) = data.get("output").filter(|o| !o.is_null()) {
                    let out = match o {
                        Value::String(t) if t.trim().is_empty() => None,
                        Value::String(t) => Some(
                            serde_json::from_str::<Value>(t).unwrap_or(Value::String(t.clone())),
                        ),
                        other => Some(other.clone()),
                    };
                    if let Some(out) = out {
                        d.insert("output".into(), out);
                    }
                }
                "end"
            }
            "manual" => {
                let mut instr = s(data, "instructions").unwrap_or_default();
                if let Some(a) = s(data, "assignee") {
                    if !instr.is_empty() {
                        instr.push_str("\n\n");
                    }
                    instr.push_str(&format!("Responsable (v0): {a}"));
                }
                put(
                    &mut d,
                    "instructions",
                    truncate((!instr.is_empty()).then_some(instr), MAX_TEXT_LEN),
                );
                put(
                    &mut d,
                    "confirmLabel",
                    truncate(s(data, "confirmLabel"), MAX_LABEL_LEN),
                );
                "human_task"
            }
            "http" => {
                let method = s(data, "method")
                    .map(|m| m.to_ascii_uppercase())
                    .filter(|m| matches!(m.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE"))
                    .unwrap_or_else(|| "GET".into());
                d.insert("method".into(), Value::String(method));
                d.insert(
                    "url".into(),
                    Value::String(s(data, "url").unwrap_or_default()),
                );
                match data.get("headers") {
                    Some(Value::String(h)) if !h.trim().is_empty() => {
                        match serde_json::from_str::<Map<String, Value>>(h) {
                            Ok(map) => {
                                let mut headers = Map::new();
                                for (k, v) in map {
                                    let v = match v {
                                        Value::String(v) => v,
                                        other => other.to_string(),
                                    };
                                    headers.insert(k, Value::String(v));
                                }
                                if !headers.is_empty() {
                                    d.insert("headers".into(), Value::Object(headers));
                                }
                            }
                            Err(_) => notes.push(format!(
                                "nodo {id}: las cabeceras no eran JSON válido y no se migraron"
                            )),
                        }
                    }
                    Some(Value::Object(map)) if !map.is_empty() => {
                        let headers: Map<String, Value> = map
                            .iter()
                            .map(|(k, v)| {
                                let v = match v {
                                    Value::String(v) => v.clone(),
                                    other => other.to_string(),
                                };
                                (k.clone(), Value::String(v))
                            })
                            .collect();
                        d.insert("headers".into(), Value::Object(headers));
                    }
                    _ => {}
                }
                match data.get("body") {
                    Some(Value::String(b)) if !b.trim().is_empty() => {
                        d.insert(
                            "body".into(),
                            serde_json::from_str::<Value>(b).unwrap_or(Value::String(b.clone())),
                        );
                    }
                    Some(v @ (Value::Object(_) | Value::Array(_))) => {
                        d.insert("body".into(), v.clone());
                    }
                    _ => {}
                }
                if let Some(t) = number(data, "timeout").filter(|t| *t > 0.0) {
                    let t = (t.ceil() as u64).clamp(1, MAX_HTTP_TIMEOUT_SECS);
                    d.insert("timeoutSecs".into(), Value::from(t));
                }
                if let Some(r) = number(data, "retries").filter(|r| *r > 0.0) {
                    let r = (r as u64).min(MAX_RETRIES as u64);
                    d.insert("retries".into(), Value::from(r));
                }
                "http_request"
            }
            "script" => {
                let lang = s(data, "language").unwrap_or_else(|| "javascript".into());
                let code = s(data, "code").unwrap_or_default();
                let text = format!(
                    "Script de la v0 ({lang}); la 0.2 no ejecuta código:\n\n```{lang}\n{code}\n```"
                );
                put(&mut d, "text", truncate(Some(text), MAX_TEXT_LEN));
                notes.push(format!(
                    "nodo {id}: script convertido en nota (no se ejecuta)"
                ));
                "note"
            }
            "webhook" => {
                has_webhook = true;
                if !has_start && !webhook_as_start {
                    webhook_as_start = true;
                    if !d.contains_key("label") {
                        d.insert("label".into(), Value::String("Webhook".into()));
                    }
                    "start"
                } else {
                    let path = s(data, "path").unwrap_or_default();
                    put(
                        &mut d,
                        "text",
                        Some(format!(
                            "Webhook de la v0 (ruta: {path}). Usa el webhook del flow en la 0.2."
                        )),
                    );
                    "note"
                }
            }
            "notification" => {
                let mut text = String::from("Notificación de la v0 (no se envía en la 0.2):");
                for (k, label) in [
                    ("channel", "Canal"),
                    ("recipients", "Destinatarios"),
                    ("subject", "Asunto"),
                    ("message", "Mensaje"),
                ] {
                    if let Some(v) = s(data, k) {
                        text.push_str(&format!("\n{label}: {v}"));
                    }
                }
                put(&mut d, "text", truncate(Some(text), MAX_TEXT_LEN));
                notes.push(format!("nodo {id}: notificación convertida en nota"));
                "note"
            }
            "condition" => {
                let expr = s(data, "expression").unwrap_or_default();
                let true_label = truncate(s(data, "trueLabel"), MAX_LABEL_LEN);
                let false_label = truncate(s(data, "falseLabel"), MAX_LABEL_LEN);
                put(&mut d, "trueLabel", true_label.clone());
                put(&mut d, "falseLabel", false_label.clone());
                match parse_expression(&expr) {
                    Some((path, op, value)) => {
                        d.insert("path".into(), Value::String(path));
                        d.insert("op".into(), Value::String(op.into()));
                        d.insert("value".into(), value);
                    }
                    None => {
                        let desc = format!("Expresión de la v0 (revisar): {expr}");
                        d.insert(
                            "description".into(),
                            Value::String(desc.chars().take(MAX_DESCRIPTION_LEN).collect()),
                        );
                        notes.push(format!(
                            "nodo {id}: la expresión {expr:?} no se pudo convertir; revisa la condición"
                        ));
                    }
                }
                condition_labels.push((id.clone(), true_label, false_label));
                "condition"
            }
            "delay" => {
                let unit = s(data, "unit")
                    .filter(|u| matches!(u.as_str(), "seconds" | "minutes" | "hours" | "days"))
                    .unwrap_or_else(|| "seconds".into());
                let amount = number(data, "seconds")
                    .or_else(|| number(data, "amount"))
                    .map(|a| a.max(1.0).round() as u64)
                    .unwrap_or(60);
                d.insert("amount".into(), Value::from(amount));
                d.insert("unit".into(), Value::String(unit));
                "delay"
            }
            other => {
                notes.push(format!(
                    "nodo {id}: tipo desconocido {other:?} convertido en nota"
                ));
                put(
                    &mut d,
                    "text",
                    Some(format!("Nodo de la v0 de tipo {other}")),
                );
                "note"
            }
        };
        out_nodes.push(json!({
            "id": id,
            "type": new_type,
            "position": position,
            "data": Value::Object(d),
        }));
    }

    // Aristas: solo id, source, target, label y sourceHandle (true/false en condiciones).
    let raw_edges = edges.as_array().unwrap_or(&empty);
    let mut out_edges: Vec<Map<String, Value>> = raw_edges
        .iter()
        .map(|e| {
            let mut m = Map::new();
            for k in ["id", "source", "target"] {
                m.insert(
                    k.into(),
                    e.get(k).cloned().unwrap_or(Value::String(String::new())),
                );
            }
            if let Some(Value::String(l)) = e.get("label")
                && !l.is_empty()
            {
                m.insert(
                    "label".into(),
                    Value::String(l.chars().take(MAX_LABEL_LEN).collect()),
                );
            }
            if let Some(Value::String(h)) = e.get("sourceHandle") {
                m.insert("sourceHandle".into(), Value::String(h.clone()));
            }
            m
        })
        .collect();
    let cond_ids: Vec<&str> = condition_labels.iter().map(|c| c.0.as_str()).collect();
    for e in &mut out_edges {
        let from_condition = e
            .get("source")
            .and_then(Value::as_str)
            .is_some_and(|src| cond_ids.contains(&src));
        let valid_handle = matches!(
            e.get("sourceHandle").and_then(Value::as_str),
            Some("true" | "false")
        );
        if !from_condition || !valid_handle {
            e.remove("sourceHandle");
        }
    }
    // Salidas de condiciones sin sourceHandle: se deducen de la etiqueta de la arista.
    for (cid, tl, fl) in &condition_labels {
        let idx: Vec<usize> = out_edges
            .iter()
            .enumerate()
            .filter(|(_, e)| e.get("source").and_then(Value::as_str) == Some(cid.as_str()))
            .map(|(i, _)| i)
            .collect();
        for &i in &idx {
            if out_edges[i].contains_key("sourceHandle") {
                continue;
            }
            let label = out_edges[i]
                .get("label")
                .and_then(Value::as_str)
                .map(|l| l.trim().to_lowercase());
            let Some(label) = label else { continue };
            let is_true = ["true", "sí", "si", "yes"].contains(&label.as_str())
                || tl
                    .as_ref()
                    .is_some_and(|t| t.trim().to_lowercase() == label);
            let is_false = ["false", "no"].contains(&label.as_str())
                || fl
                    .as_ref()
                    .is_some_and(|f| f.trim().to_lowercase() == label);
            if is_true != is_false {
                out_edges[i].insert(
                    "sourceHandle".into(),
                    Value::String(if is_true { "true" } else { "false" }.into()),
                );
            }
        }
        // Dos salidas y solo una deducida: la otra es la contraria.
        if idx.len() == 2 {
            let h: Vec<Option<String>> = idx
                .iter()
                .map(|&i| {
                    out_edges[i]
                        .get("sourceHandle")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
                .collect();
            match (&h[0], &h[1]) {
                (Some(a), None) => {
                    let other = if a == "true" { "false" } else { "true" };
                    out_edges[idx[1]].insert("sourceHandle".into(), Value::String(other.into()));
                }
                (None, Some(b)) => {
                    let other = if b == "true" { "false" } else { "true" };
                    out_edges[idx[0]].insert("sourceHandle".into(), Value::String(other.into()));
                }
                _ => {}
            }
        }
    }

    // Disparadores: sin secretos (el webhook de la 0.2 usa su propio token).
    let mut out_triggers: Vec<Value> = Vec::new();
    for t in triggers.as_array().unwrap_or(&empty) {
        let Some(tt) = t
            .get("type")
            .and_then(Value::as_str)
            .filter(|tt| matches!(*tt, "manual" | "cron" | "webhook"))
        else {
            continue;
        };
        let mut obj = Map::new();
        obj.insert("type".into(), Value::String(tt.into()));
        if let Some(Value::Object(c)) = t.get("config") {
            let clean: Map<String, Value> = c
                .iter()
                .filter(|(k, _)| {
                    !matches!(
                        k.to_ascii_lowercase().as_str(),
                        "token" | "secret" | "password"
                    )
                })
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if clean.len() != c.len() {
                notes.push(
                    "se quitaron tokens de los disparadores (genera uno nuevo en la 0.2)".into(),
                );
            }
            if !clean.is_empty() {
                obj.insert("config".into(), Value::Object(clean));
            }
        }
        out_triggers.push(Value::Object(obj));
    }
    if has_webhook {
        notes.push(
            "el token del webhook de la v0 no se migra: genera uno nuevo desde la 0.2".into(),
        );
        if !out_triggers
            .iter()
            .any(|t| t.get("type").and_then(Value::as_str) == Some("webhook"))
        {
            out_triggers.push(json!({ "type": "webhook" }));
        }
    }

    Converted {
        nodes: Value::Array(out_nodes),
        edges: Value::Array(out_edges.into_iter().map(Value::Object).collect()),
        triggers: Value::Array(out_triggers),
        notes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kimeku_server::domain::flows::graph;

    fn node(id: &str, t: &str, data: Value) -> Value {
        json!({ "id": id, "type": t, "position": { "x": 1, "y": 2 }, "data": data })
    }

    #[test]
    fn expressions() {
        assert_eq!(
            parse_expression("input.status === 'ok'"),
            Some(("input.status".into(), "eq", json!("ok")))
        );
        assert_eq!(
            parse_expression("vars.total > 10"),
            Some(("vars.total".into(), "gt", json!(10)))
        );
        assert_eq!(
            parse_expression("input.a != false"),
            Some(("input.a".into(), "ne", json!(false)))
        );
        assert_eq!(parse_expression("x.y == 1"), None);
        assert_eq!(parse_expression("input.a && input.b"), None);
        assert_eq!(parse_expression("input.a == 1 && input.b == 2"), None);
    }

    #[test]
    fn full_flow_maps_and_validates() {
        let nodes = json!([
            node(
                "webhook_1",
                "webhook",
                json!({ "label": "Entrada", "path": "deploy", "token": "s3cr3t" })
            ),
            node(
                "manual_1",
                "manual",
                json!({ "label": "Aprobar", "assignee": "Ana", "instructions": "Revisa", "confirmLabel": "OK" })
            ),
            node(
                "http_1",
                "http",
                json!({ "method": "post", "url": "https://example.com/x", "headers": "{\"Authorization\": \"Bearer abc\"}", "body": "{\"a\":1}", "timeout": 120, "retries": 9 })
            ),
            node(
                "cond_1",
                "condition",
                json!({ "expression": "input.status === 'ok'", "trueLabel": "Sí", "falseLabel": "No" })
            ),
            node(
                "script_1",
                "script",
                json!({ "language": "python", "code": "print(1)" })
            ),
            node(
                "notif_1",
                "notification",
                json!({ "channel": "email", "recipients": "a@b.c", "message": "hola" })
            ),
            node(
                "delay_1",
                "delay",
                json!({ "seconds": 5, "unit": "minutes" })
            ),
            node("end_1", "end", json!({ "label": "Fin", "output": "" })),
            node("end_2", "end", json!({}))
        ]);
        let edges = json!([
            { "id": "e1", "source": "webhook_1", "target": "manual_1" },
            { "id": "e2", "source": "manual_1", "target": "http_1" },
            { "id": "e3", "source": "http_1", "target": "cond_1" },
            { "id": "e4", "source": "cond_1", "target": "script_1", "label": "Sí" },
            { "id": "e5", "source": "cond_1", "target": "end_2" },
            { "id": "e6", "source": "script_1", "target": "notif_1" },
            { "id": "e7", "source": "notif_1", "target": "delay_1" },
            { "id": "e8", "source": "delay_1", "target": "end_1" }
        ]);
        let triggers = json!([{ "type": "webhook", "config": { "token": "x", "path": "deploy" } }]);
        let c = convert(&nodes, &edges, &triggers);
        let types: Vec<&str> = c
            .nodes
            .as_array()
            .unwrap()
            .iter()
            .map(|n| n["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            types,
            [
                "start",
                "human_task",
                "http_request",
                "condition",
                "note",
                "note",
                "delay",
                "end",
                "end"
            ]
        );
        let g = graph::parse(&c.nodes, &c.edges, &c.triggers).expect("grafo válido");
        assert_eq!(g.start().id, "webhook_1");
        let http = &c.nodes[2]["data"];
        assert_eq!(http["method"], "POST");
        assert_eq!(http["timeoutSecs"], 30);
        assert_eq!(http["retries"], 5);
        assert_eq!(http["headers"]["Authorization"], "Bearer abc");
        assert_eq!(http["body"], json!({ "a": 1 }));
        assert!(
            c.nodes[1]["data"]["instructions"]
                .as_str()
                .unwrap()
                .contains("Ana")
        );
        assert!(
            c.nodes[4]["data"]["text"]
                .as_str()
                .unwrap()
                .contains("print(1)")
        );
        assert_eq!(c.edges[3]["sourceHandle"], "true");
        assert_eq!(c.edges[4]["sourceHandle"], "false");
        assert!(!c.triggers.to_string().contains("token"));
        assert!(!c.nodes.to_string().contains("s3cr3t"));
    }

    #[test]
    fn unparseable_condition_fails_validation() {
        let nodes = json!([
            node("s", "start", json!({})),
            node("c", "condition", json!({ "expression": "algo raro" })),
            node("e", "end", json!({}))
        ]);
        let edges = json!([
            { "id": "a", "source": "s", "target": "c" },
            { "id": "b", "source": "c", "target": "e" }
        ]);
        let c = convert(&nodes, &edges, &Value::Null);
        assert!(graph::parse(&c.nodes, &c.edges, &c.triggers).is_err());
        assert!(c.notes.iter().any(|n| n.contains("algo raro")));
    }

    #[test]
    fn second_webhook_becomes_note() {
        let nodes = json!([
            node("s", "start", json!({})),
            node("w", "webhook", json!({ "path": "x" })),
            node("e", "end", json!({}))
        ]);
        let edges = json!([{ "id": "a", "source": "s", "target": "e" }]);
        let c = convert(&nodes, &edges, &json!([]));
        assert_eq!(c.nodes[1]["type"], "note");
        assert!(graph::parse(&c.nodes, &c.edges, &c.triggers).is_ok());
        assert_eq!(c.triggers, json!([{ "type": "webhook" }]));
    }
}
