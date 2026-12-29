//! Pasos estructurados de un proceso (`processes.steps`).
//!
//! Se validan estrictamente (forma con serde + límites) porque son la base de la
//! ejecución guiada y de los futuros agentes guía: un agente necesita saber en qué
//! paso está la persona, qué tipo de paso es, quién es responsable y qué sigue.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::AppError;

pub const MAX_STEPS: usize = 200;
pub const MAX_STEP_ID: usize = 100;
pub const MAX_STEP_TITLE: usize = 200;
pub const MAX_STEP_DESCRIPTION: usize = 20_000;
pub const MAX_STEP_ROLE: usize = 100;
pub const MAX_STEP_IO_ITEMS: usize = 50;
pub const MAX_STEP_IO_LEN: usize = 500;
pub const MAX_STEP_DONE: usize = 2_000;

/// Tipo de paso.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum StepKind {
    Manual,
    Review,
    Approval,
    Automated,
    Note,
}

/// Un paso del proceso.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProcessStep {
    /// Identificador estable del paso dentro del proceso (lo genera el cliente).
    pub id: String,
    pub title: String,
    /// Markdown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub kind: StepKind,
    /// Rol o puesto responsable (texto libre, p. ej. "Contabilidad").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub responsible_role: Option<String>,
    /// Usuario responsable (de la misma organización).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub responsible_user_id: Option<String>,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default)]
    pub outputs: Vec<String>,
    /// Criterio de "terminado".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done_criteria: Option<String>,
}

fn too_long(s: &str, max: usize) -> bool {
    s.chars().count() > max
}

/// Valida forma y límites. No comprueba en BD `responsibleUserId` (ver [`responsible_user_ids`]).
pub fn validate(steps: &[ProcessStep]) -> Result<(), AppError> {
    if steps.len() > MAX_STEPS {
        return Err(AppError::bad_request(format!(
            "un proceso admite como máximo {MAX_STEPS} pasos"
        )));
    }
    let mut seen = std::collections::HashSet::new();
    for (i, s) in steps.iter().enumerate() {
        let n = i + 1;
        let id = s.id.trim();
        if id.is_empty() || too_long(id, MAX_STEP_ID) || id.chars().any(char::is_control) {
            return Err(AppError::bad_request(format!(
                "paso {n}: id vacío o demasiado largo"
            )));
        }
        if !seen.insert(id.to_owned()) {
            return Err(AppError::bad_request(format!("paso {n}: id repetido")));
        }
        if s.title.trim().is_empty() || too_long(&s.title, MAX_STEP_TITLE) {
            return Err(AppError::bad_request(format!(
                "paso {n}: el título es obligatorio (máx. {MAX_STEP_TITLE} caracteres)"
            )));
        }
        if s.description
            .as_deref()
            .is_some_and(|d| too_long(d, MAX_STEP_DESCRIPTION))
        {
            return Err(AppError::bad_request(format!(
                "paso {n}: descripción demasiado larga (máx. {MAX_STEP_DESCRIPTION})"
            )));
        }
        if s.responsible_role
            .as_deref()
            .is_some_and(|r| too_long(r, MAX_STEP_ROLE))
        {
            return Err(AppError::bad_request(format!(
                "paso {n}: rol responsable demasiado largo"
            )));
        }
        if s.responsible_user_id
            .as_deref()
            .is_some_and(|r| r.is_empty() || too_long(r, MAX_STEP_ID))
        {
            return Err(AppError::bad_request(format!(
                "paso {n}: usuario responsable no válido"
            )));
        }
        for (label, list) in [("entradas", &s.inputs), ("salidas", &s.outputs)] {
            if list.len() > MAX_STEP_IO_ITEMS || list.iter().any(|x| too_long(x, MAX_STEP_IO_LEN)) {
                return Err(AppError::bad_request(format!(
                    "paso {n}: {label} no válidas (máx. {MAX_STEP_IO_ITEMS} de {MAX_STEP_IO_LEN} caracteres)"
                )));
            }
        }
        if s.done_criteria
            .as_deref()
            .is_some_and(|d| too_long(d, MAX_STEP_DONE))
        {
            return Err(AppError::bad_request(format!(
                "paso {n}: criterio de terminado demasiado largo"
            )));
        }
    }
    Ok(())
}

/// Ids de usuario responsables (sin repetir), para comprobar que existen en la organización.
pub fn responsible_user_ids(steps: &[ProcessStep]) -> Vec<String> {
    let mut ids: Vec<String> = steps
        .iter()
        .filter_map(|s| s.responsible_user_id.clone())
        .collect();
    ids.sort();
    ids.dedup();
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(id: &str) -> ProcessStep {
        ProcessStep {
            id: id.into(),
            title: "Paso".into(),
            description: None,
            kind: StepKind::Manual,
            responsible_role: None,
            responsible_user_id: None,
            inputs: vec![],
            outputs: vec![],
            done_criteria: None,
        }
    }

    #[test]
    fn rejects_unknown_fields_and_kinds() {
        let bad: Result<Vec<ProcessStep>, _> =
            serde_json::from_str(r#"[{"id":"a","title":"t","kind":"manual","extra":1}]"#);
        assert!(bad.is_err());
        let bad: Result<Vec<ProcessStep>, _> =
            serde_json::from_str(r#"[{"id":"a","title":"t","kind":"magic"}]"#);
        assert!(bad.is_err());
        let ok: Vec<ProcessStep> = serde_json::from_str(
            r#"[{"id":"a","title":"t","kind":"approval","inputs":["x"],"doneCriteria":"ok"}]"#,
        )
        .unwrap();
        assert_eq!(ok[0].kind, StepKind::Approval);
    }

    #[test]
    fn validates_limits() {
        assert!(validate(&[step("a"), step("b")]).is_ok());
        assert!(validate(&[step("a"), step("a")]).is_err());
        assert!(validate(&[step("")]).is_err());
        let many: Vec<_> = (0..=MAX_STEPS).map(|i| step(&i.to_string())).collect();
        assert!(validate(&many).is_err());
        let mut s = step("a");
        s.title = "x".repeat(MAX_STEP_TITLE + 1);
        assert!(validate(&[s]).is_err());
        let mut s = step("a");
        s.inputs = vec!["x".into(); MAX_STEP_IO_ITEMS + 1];
        assert!(validate(&[s]).is_err());
    }
}
