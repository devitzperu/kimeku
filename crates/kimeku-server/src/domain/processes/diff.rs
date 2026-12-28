//! Diferencias entre dos instantáneas de un proceso: por campo y, en los campos de
//! texto, por líneas (crate `similar`).

use serde::Serialize;
use serde_json::{Map, Value};
use similar::{ChangeTag, TextDiff};
use utoipa::ToSchema;

/// Campos de texto a los que se añade un diff por líneas.
const TEXT_FIELDS: &[&str] = &["title", "description"];

/// Tipo de línea en un diff de texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum LineTag {
    Equal,
    Delete,
    Insert,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct LineChange {
    pub tag: LineTag,
    pub value: String,
}

/// Un campo que cambió.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct FieldChange {
    pub field: String,
    #[schema(value_type = Object)]
    pub old: Value,
    #[schema(value_type = Object)]
    pub new: Value,
    /// Solo en campos de texto.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<LineChange>>,
}

fn as_map(v: &Value) -> Map<String, Value> {
    match v {
        Value::Object(m) => m.clone(),
        _ => Map::new(),
    }
}

/// Campos distintos entre `old` y `new` (objetos JSON), en orden estable.
pub fn changed_fields(old: &Value, new: &Value) -> Vec<(String, Value, Value)> {
    let (a, b) = (as_map(old), as_map(new));
    let mut keys: Vec<&String> = a.keys().chain(b.keys()).collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .filter_map(|k| {
            let va = a.get(k).cloned().unwrap_or(Value::Null);
            let vb = b.get(k).cloned().unwrap_or(Value::Null);
            (va != vb).then(|| (k.clone(), va, vb))
        })
        .collect()
}

/// `(before, after)` con solo los campos que cambiaron, para `activity_log`.
pub fn before_after(old: &Value, new: &Value) -> (Value, Value) {
    let mut before = Map::new();
    let mut after = Map::new();
    for (k, va, vb) in changed_fields(old, new) {
        before.insert(k.clone(), va);
        after.insert(k, vb);
    }
    (Value::Object(before), Value::Object(after))
}

/// Diff por líneas de dos textos.
pub fn line_diff(old: &str, new: &str) -> Vec<LineChange> {
    let diff = TextDiff::configure()
        .timeout(std::time::Duration::from_millis(500))
        .diff_lines(old, new);
    diff.iter_all_changes()
        .map(|c| LineChange {
            tag: match c.tag() {
                ChangeTag::Equal => LineTag::Equal,
                ChangeTag::Delete => LineTag::Delete,
                ChangeTag::Insert => LineTag::Insert,
            },
            value: c.value().trim_end_matches(['\n', '\r']).to_owned(),
        })
        .collect()
}

/// Diff completo por campo entre dos instantáneas.
pub fn field_diff(old: &Value, new: &Value) -> Vec<FieldChange> {
    changed_fields(old, new)
        .into_iter()
        .map(|(field, va, vb)| {
            let lines = TEXT_FIELDS.contains(&field.as_str()).then(|| {
                line_diff(
                    va.as_str().unwrap_or_default(),
                    vb.as_str().unwrap_or_default(),
                )
            });
            FieldChange {
                field,
                old: va,
                new: vb,
                lines,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_changed_fields_with_line_diff() {
        let a = json!({"title": "A", "description": "uno\ndos\ntres", "tagIds": ["t1"]});
        let b = json!({"title": "A", "description": "uno\nDOS\ntres", "tagIds": ["t1", "t2"]});
        let d = field_diff(&a, &b);
        assert_eq!(d.len(), 2);
        assert_eq!(d[0].field, "description");
        let lines = d[0].lines.as_ref().unwrap();
        assert!(
            lines
                .iter()
                .any(|l| l.tag == LineTag::Delete && l.value == "dos")
        );
        assert!(
            lines
                .iter()
                .any(|l| l.tag == LineTag::Insert && l.value == "DOS")
        );
        assert_eq!(d[1].field, "tagIds");
        assert!(d[1].lines.is_none());
        let (before, after) = before_after(&a, &b);
        assert_eq!(before["tagIds"], json!(["t1"]));
        assert_eq!(after["tagIds"], json!(["t1", "t2"]));
        assert!(before.get("title").is_none());
    }
}
