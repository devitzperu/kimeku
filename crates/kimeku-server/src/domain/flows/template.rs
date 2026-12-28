//! Plantillas simples `{{ camino.al.valor }}` resueltas con JSON pointer.
//!
//! **No hay expresiones ni evaluación de código**: solo se sustituye un camino del
//! contexto (`input`, `vars`, `nodes`, `execution`). Reglas:
//! - Un texto que es exactamente `{{ camino }}` se sustituye por el valor JSON tal cual.
//! - Dentro de un texto, cada `{{ camino }}` se sustituye por su representación textual
//!   (los textos sin comillas; lo demás como JSON compacto; `null`/ausente → vacío).
//! - Caminos no válidos se dejan literalmente.

use serde_json::{Map, Value};

use super::graph::valid_path;

/// Tamaño máximo del resultado de renderizar una plantilla.
pub const MAX_RENDERED_BYTES: usize = 1024 * 1024;

/// Convierte `input.a.0` en el JSON pointer `/input/a/0`.
pub fn to_pointer(path: &str) -> String {
    let mut p = String::with_capacity(path.len() + 1);
    for seg in path.split('.') {
        p.push('/');
        p.push_str(&seg.replace('~', "~0").replace('/', "~1"));
    }
    p
}

/// Resuelve un camino en el contexto (`None` si no existe o el camino no es válido).
pub fn resolve<'a>(ctx: &'a Value, path: &str) -> Option<&'a Value> {
    if !valid_path(path) {
        return None;
    }
    ctx.pointer(&to_pointer(path))
}

fn as_text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Recorre `s` y llama a `f` con cada camino entre `{{ }}`; devuelve el texto resultante.
fn interpolate(s: &str, mut f: impl FnMut(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(start) = rest.find("{{") {
        let Some(end_rel) = rest[start + 2..].find("}}") else {
            break;
        };
        let inner = rest[start + 2..start + 2 + end_rel].trim();
        out.push_str(&rest[..start]);
        match f(inner) {
            Some(rep) => out.push_str(&rep),
            None => out.push_str(&rest[start..start + 2 + end_rel + 2]),
        }
        rest = &rest[start + 2 + end_rel + 2..];
    }
    out.push_str(rest);
    out
}

/// Si `s` es exactamente `{{ camino }}`, devuelve el camino.
fn whole_placeholder(s: &str) -> Option<&str> {
    let t = s.trim();
    let inner = t.strip_prefix("{{")?.strip_suffix("}}")?;
    if inner.contains("{{") || inner.contains("}}") {
        return None;
    }
    let inner = inner.trim();
    valid_path(inner).then_some(inner)
}

/// Renderiza un texto (interpolación textual).
pub fn render_str(s: &str, ctx: &Value) -> String {
    interpolate(s, |path| {
        valid_path(path).then(|| resolve(ctx, path).map(as_text).unwrap_or_default())
    })
}

/// Renderiza un texto destinado a una URL: los valores interpolados se codifican
/// (percent-encoding de todo lo que no sea `A-Za-z0-9-._~`), así no pueden cambiar
/// el esquema, el host ni la estructura de la URL.
pub fn render_url(s: &str, ctx: &Value) -> String {
    interpolate(s, |path| {
        valid_path(path).then(|| {
            let raw = resolve(ctx, path).map(as_text).unwrap_or_default();
            percent_encode(&raw)
        })
    })
}

pub fn percent_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Renderiza una plantilla JSON (recursiva sobre objetos y arreglos).
pub fn render_value(v: &Value, ctx: &Value) -> Value {
    match v {
        Value::String(s) => {
            if let Some(path) = whole_placeholder(s) {
                resolve(ctx, path).cloned().unwrap_or(Value::Null)
            } else if s.contains("{{") {
                Value::String(render_str(s, ctx))
            } else {
                v.clone()
            }
        }
        Value::Array(a) => Value::Array(a.iter().map(|x| render_value(x, ctx)).collect()),
        Value::Object(o) => {
            let mut m = Map::with_capacity(o.len());
            for (k, x) in o {
                m.insert(k.clone(), render_value(x, ctx));
            }
            Value::Object(m)
        }
        other => other.clone(),
    }
}

/// Como [`render_value`] pero falla si el resultado supera [`MAX_RENDERED_BYTES`].
pub fn render_value_limited(v: &Value, ctx: &Value) -> Result<Value, String> {
    let out = render_value(v, ctx);
    if out.to_string().len() > MAX_RENDERED_BYTES {
        return Err("el resultado de la plantilla es demasiado grande".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn whole_and_inline() {
        let ctx =
            json!({"input": {"a": {"b": [10, 20]}, "name": "Ana", "o": {"x": 1}}, "vars": {}});
        assert_eq!(render_value(&json!("{{ input.a.b.1 }}"), &ctx), json!(20));
        assert_eq!(render_value(&json!("{{input.o}}"), &ctx), json!({"x": 1}));
        assert_eq!(
            render_value(&json!("Hola {{ input.name }}!"), &ctx),
            json!("Hola Ana!")
        );
        assert_eq!(
            render_value(&json!("x={{ input.nope }}"), &ctx),
            json!("x=")
        );
        assert_eq!(
            render_value(&json!("{{ process.env }}"), &ctx),
            json!("{{ process.env }}")
        );
        assert_eq!(
            render_value(&json!({"k": ["{{ input.name }}", 1]}), &ctx),
            json!({"k": ["Ana", 1]})
        );
    }

    #[test]
    fn no_code_evaluation() {
        let ctx = json!({"input": {"a": 1}});
        assert_eq!(render_str("{{ input.a + 1 }}", &ctx), "{{ input.a + 1 }}");
        assert_eq!(
            render_str("{{ constructor.constructor('x')() }}", &ctx),
            "{{ constructor.constructor('x')() }}"
        );
    }

    #[test]
    fn url_values_are_encoded() {
        let ctx = json!({"input": {"q": "a b/../@evil.com?x=1#"}});
        assert_eq!(
            render_url("https://api.example.com/s/{{ input.q }}", &ctx),
            "https://api.example.com/s/a%20b%2F..%2F%40evil.com%3Fx%3D1%23"
        );
    }
}
