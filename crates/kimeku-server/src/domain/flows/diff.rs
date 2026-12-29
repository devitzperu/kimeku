//! Diferencias entre dos versiones de un flow (por id de nodo/arista).

use std::collections::BTreeMap;

use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

/// Un elemento cambiado: antes y después.
#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct Changed {
    pub id: String,
    pub before: Value,
    pub after: Value,
}

/// Diferencias de una colección (nodos o aristas).
#[derive(Debug, Clone, Default, Serialize, ToSchema)]
pub struct CollectionDiff {
    pub added: Vec<Value>,
    pub removed: Vec<Value>,
    pub changed: Vec<Changed>,
}

impl CollectionDiff {
    pub fn counts(&self) -> Value {
        serde_json::json!({
            "added": self.added.len(),
            "removed": self.removed.len(),
            "changed": self.changed.len(),
        })
    }
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty()
    }
}

fn by_id(list: &Value) -> BTreeMap<String, &Value> {
    list.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|v| Some((v.get("id")?.as_str()?.to_string(), v)))
                .collect()
        })
        .unwrap_or_default()
}

/// Compara dos arreglos de objetos con `id`.
pub fn diff_collection(before: &Value, after: &Value) -> CollectionDiff {
    let b = by_id(before);
    let a = by_id(after);
    let mut d = CollectionDiff::default();
    for (id, v) in &a {
        match b.get(id) {
            None => d.added.push((*v).clone()),
            Some(old) if old != v => d.changed.push(Changed {
                id: id.clone(),
                before: (*old).clone(),
                after: (*v).clone(),
            }),
            _ => {}
        }
    }
    for (id, v) in &b {
        if !a.contains_key(id) {
            d.removed.push((*v).clone());
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn detects_added_removed_changed() {
        let before = json!([{"id": "a", "x": 1}, {"id": "b", "x": 1}]);
        let after = json!([{"id": "a", "x": 2}, {"id": "c", "x": 1}]);
        let d = diff_collection(&before, &after);
        assert_eq!(d.added.len(), 1);
        assert_eq!(d.removed[0]["id"], "b");
        assert_eq!(d.changed[0].id, "a");
    }
}
