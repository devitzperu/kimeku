//! Definición de un flow (nodos + aristas, compatible con `@xyflow/react`) y su validación.
//!
//! Formato (el mismo que edita el frontend):
//! - nodo: `{ "id", "type", "position": {"x","y"}, "data": {...} }`
//! - arista: `{ "id", "source", "target", "sourceHandle"?, "label"? }`
//!
//! La validación es estricta y se hace al guardar (y otra vez al ejecutar):
//! ids únicos, aristas con nodos existentes, un único `start`, al menos un `end`,
//! sin ciclos (DAG), límites de tamaño y `data` validada por tipo (campos desconocidos = error).
//! Lo que se guarda es la forma **canónica** (se descartan campos de UI como `measured`,
//! `selected` o `width`).
//!
//! Tipos de nodo:
//! - `start`: punto de entrada (sin aristas de entrada). Uno y solo uno.
//! - `end`: fin de una rama (sin aristas de salida). `output` (plantilla JSON) es el resultado.
//! - `set`: asigna valores en `vars.<clave>`; los valores son plantillas JSON.
//! - `condition`: compara un camino del contexto con un literal (`eq`, `ne`, `gt`, `lt`,
//!   `contains`, `exists`). Sus aristas de salida llevan `sourceHandle` `"true"` o `"false"`.
//! - `delay`: espera `amount` `unit` (máx. 7 días) reprogramando la ejecución.
//! - `http_request`: petición HTTP saliente con protección SSRF (ver `ssrf`).
//! - `human_task`: pausa la ejecución (`WAITING_INPUT`) hasta que una persona la completa.
//! - `note`: documentación; no hace nada.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;

use super::cron::{self, CronConfig, MAX_CRON_TRIGGERS};

pub const MAX_NODES: usize = 200;
pub const MAX_EDGES: usize = 400;
pub const MAX_ID_LEN: usize = 100;
pub const MAX_NAME_LEN: usize = 200;
pub const MAX_LABEL_LEN: usize = 200;
pub const MAX_DESCRIPTION_LEN: usize = 5_000;
pub const MAX_TEXT_LEN: usize = 20_000;
pub const MAX_URL_LEN: usize = 2_048;
pub const MAX_HEADERS: usize = 30;
pub const MAX_HEADER_VALUE_LEN: usize = 4_096;
pub const MAX_SET_KEYS: usize = 50;
pub const MAX_PATH_LEN: usize = 300;
/// Tamaño máximo del JSON de `data` de un nodo.
pub const MAX_NODE_DATA_BYTES: usize = 64 * 1024;
/// Tamaño máximo de la definición completa (nodos + aristas + triggers).
pub const MAX_DEFINITION_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_TRIGGERS: usize = 10;
pub const MAX_RETRIES: u8 = 5;
pub const MAX_HTTP_TIMEOUT_SECS: u64 = 30;
pub const MAX_DELAY_SECS: u64 = 7 * 24 * 3600;

/// Error de validación (mensaje apto para el cliente).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct GraphError(pub String);

fn err<T>(msg: impl Into<String>) -> Result<T, GraphError> {
    Err(GraphError(msg.into()))
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, ToSchema)]
pub struct Position {
    pub x: f64,
    pub y: f64,
}

/// Nodo tal como llega del editor. `data` se valida según `type`.
#[derive(Debug, Clone, Deserialize, ToSchema)]
pub struct RawNode {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: String,
    pub position: Position,
    #[serde(default)]
    pub data: Value,
}

/// Arista (compatible con `@xyflow/react`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct Edge {
    pub id: String,
    pub source: String,
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_handle: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// Disparador declarado del flow (formato estricto; campos desconocidos = error).
///
/// - `{"type": "manual"}`: ejecución manual (`POST /flows/{id}/run`). Informativo: la
///   ejecución manual siempre está disponible para quien puede ejecutar el flow.
/// - `{"type": "webhook"}`: informativo; el webhook se habilita con su propio token.
/// - `{"type": "cron", "config": {"expression", "timezone"}}`: el planificador encola una
///   ejecución en cada ocurrencia mientras el flow está activo (ver `cron` y
///   `jobs::flow_scheduler`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(tag = "type", rename_all = "lowercase", try_from = "RawTrigger")]
pub enum Trigger {
    Manual,
    Webhook,
    Cron { config: CronConfig },
}

/// Forma de entrada de [`Trigger`]: con `serde(tag)` las variantes sin datos aceptarían
/// campos extra, así que se valida aquí (solo `type` y, para `cron`, `config`).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawTrigger {
    #[serde(rename = "type")]
    trigger_type: String,
    #[serde(default)]
    config: Option<Value>,
}

impl TryFrom<RawTrigger> for Trigger {
    type Error = String;
    fn try_from(r: RawTrigger) -> Result<Self, Self::Error> {
        match (r.trigger_type.as_str(), r.config) {
            ("manual", None) => Ok(Trigger::Manual),
            ("webhook", None) => Ok(Trigger::Webhook),
            ("manual" | "webhook", Some(_)) => {
                Err(format!("el disparador {} no admite config", r.trigger_type))
            }
            ("cron", Some(c)) => serde_json::from_value(c)
                .map(|config| Trigger::Cron { config })
                .map_err(|e| format!("config de cron no válida: {e}")),
            ("cron", None) => Err("el disparador cron necesita config.expression".into()),
            (other, _) => Err(format!("tipo de disparador desconocido: {other}")),
        }
    }
}

// ───────────────────────── data por tipo ─────────────────────────

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StartData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EndData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Plantilla JSON del resultado de la ejecución.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// `clave → plantilla JSON`; se asigna en `vars.<clave>`.
    pub values: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum ConditionOp {
    Eq,
    Ne,
    Gt,
    Lt,
    Contains,
    Exists,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ConditionData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Camino del contexto, p. ej. `input.status` o `vars.total`.
    pub path: String,
    pub op: ConditionOp,
    /// Literal con el que se compara (sin plantillas). No se usa con `exists`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub true_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub false_label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "lowercase")]
pub enum DelayUnit {
    Seconds,
    Minutes,
    Hours,
    Days,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DelayData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub amount: u64,
    pub unit: DelayUnit,
}

impl DelayData {
    pub fn seconds(&self) -> u64 {
        let mult = match self.unit {
            DelayUnit::Seconds => 1,
            DelayUnit::Minutes => 60,
            DelayUnit::Hours => 3600,
            DelayUnit::Days => 86_400,
        };
        self.amount.saturating_mul(mult)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "UPPERCASE")]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HttpRequestData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub method: HttpMethod,
    /// Plantilla de URL (`http`/`https`). Los valores interpolados se codifican.
    pub url: String,
    /// Cabeceras (los valores son plantillas de texto).
    ///
    /// Al guardar, la API cifra cada valor no vacío con el llavero (`{"enc": "enc:v2:..."}`)
    /// y en las respuestas lo sustituye por [`super::secrets::REDACTED`]. Ver `secrets`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schema(value_type = BTreeMap<String, String>)]
    pub headers: BTreeMap<String, HeaderValue>,
    /// Solo informativo (respuestas de la API): cabeceras con valor guardado y ocultado.
    /// Se acepta en la entrada para que el editor pueda reenviar el nodo, y se ignora.
    #[serde(default, skip_serializing)]
    #[schema(read_only)]
    pub secret_headers: Option<Vec<String>>,
    /// Plantilla JSON del cuerpo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub body: Option<Value>,
    /// Segundos (1..=30, por defecto 30).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout_secs: Option<u64>,
    /// Reintentos con espera exponencial (0..=5).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retries: Option<u8>,
}

/// Valor de una cabecera de `http_request`: texto plano (lo que envía el editor) o cifrado
/// con el llavero (forma almacenada).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum HeaderValue {
    Plain(String),
    Encrypted(EncryptedValue),
}

/// Valor cifrado (`enc:v2:<kid>:...`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EncryptedValue {
    pub enc: String,
}

/// Longitud máxima de un valor de cabecera cifrado.
pub const MAX_ENCRYPTED_HEADER_LEN: usize = 4 * MAX_HEADER_VALUE_LEN;

/// Rechaza plantillas (`{{`) en el esquema, usuario, host o puerto de la URL: solo la ruta,
/// la consulta y el fragmento pueden llevar valores interpolados (si no, una entrada externa
/// podría elegir el destino de la petición).
pub fn check_url_authority(url: &str) -> Result<(), &'static str> {
    let (scheme, rest) = match url.find("://") {
        Some(i) => (&url[..i], &url[i + 3..]),
        None => return Err("la url debe empezar por http:// o https://"),
    };
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..end];
    if scheme.contains("{{")
        || scheme.contains("}}")
        || authority.contains("{{")
        || authority.contains("}}")
    {
        return Err("la url no puede llevar plantillas en el esquema, el host o el puerto");
    }
    if authority.is_empty() {
        return Err("la url no tiene host");
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct HumanTaskData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instructions: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_label: Option<String>,
    /// Rol mínimo de quien puede completarla (`ADMIN`, `EDITOR`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_role: Option<String>,
    /// Usuario concreto que debe completarla (un ADMIN siempre puede).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub assignee_user_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct NoteData {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

/// Tipo + datos validados de un nodo.
#[derive(Debug, Clone, PartialEq)]
pub enum NodeKind {
    Start(StartData),
    End(EndData),
    Set(SetData),
    Condition(ConditionData),
    Delay(DelayData),
    HttpRequest(HttpRequestData),
    HumanTask(HumanTaskData),
    Note(NoteData),
}

impl NodeKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            NodeKind::Start(_) => "start",
            NodeKind::End(_) => "end",
            NodeKind::Set(_) => "set",
            NodeKind::Condition(_) => "condition",
            NodeKind::Delay(_) => "delay",
            NodeKind::HttpRequest(_) => "http_request",
            NodeKind::HumanTask(_) => "human_task",
            NodeKind::Note(_) => "note",
        }
    }

    fn data_json(&self) -> Value {
        let r = match self {
            NodeKind::Start(d) => serde_json::to_value(d),
            NodeKind::End(d) => serde_json::to_value(d),
            NodeKind::Set(d) => serde_json::to_value(d),
            NodeKind::Condition(d) => serde_json::to_value(d),
            NodeKind::Delay(d) => serde_json::to_value(d),
            NodeKind::HttpRequest(d) => serde_json::to_value(d),
            NodeKind::HumanTask(d) => serde_json::to_value(d),
            NodeKind::Note(d) => serde_json::to_value(d),
        };
        r.unwrap_or(Value::Null)
    }
}

pub const NODE_TYPES: &[&str] = &[
    "start",
    "end",
    "set",
    "condition",
    "delay",
    "http_request",
    "human_task",
    "note",
];

#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: String,
    pub position: Position,
    pub kind: NodeKind,
}

impl Node {
    pub fn to_json(&self) -> Value {
        serde_json::json!({
            "id": self.id,
            "type": self.kind.type_name(),
            "position": self.position,
            "data": self.kind.data_json(),
        })
    }
}

/// Grafo validado.
#[derive(Debug, Clone, PartialEq)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub triggers: Vec<Trigger>,
}

impl Graph {
    pub fn nodes_json(&self) -> Value {
        Value::Array(self.nodes.iter().map(Node::to_json).collect())
    }
    pub fn edges_json(&self) -> Value {
        serde_json::to_value(&self.edges).unwrap_or(Value::Array(vec![]))
    }
    pub fn triggers_json(&self) -> Value {
        serde_json::to_value(&self.triggers).unwrap_or(Value::Array(vec![]))
    }
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn start(&self) -> &Node {
        // La validación garantiza que existe exactamente uno.
        self.nodes
            .iter()
            .find(|n| matches!(n.kind, NodeKind::Start(_)))
            .expect("grafo validado sin start")
    }
    pub fn incoming<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Edge> + 'a {
        self.edges.iter().filter(move |e| e.target == id)
    }
    /// Nodos que participan en la ejecución (excluye notas sueltas sin aristas).
    pub fn is_executable(&self, id: &str) -> bool {
        match self.node(id) {
            Some(n) if matches!(n.kind, NodeKind::Note(_)) => {
                self.edges.iter().any(|e| e.source == id || e.target == id)
            }
            Some(_) => true,
            None => false,
        }
    }

    /// Orden topológico estable (Kahn, desempate por orden en el arreglo de nodos).
    pub fn topo_order(&self) -> Vec<&Node> {
        let index: HashMap<&str, usize> = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.as_str(), i))
            .collect();
        let mut indeg = vec![0usize; self.nodes.len()];
        let mut out: Vec<Vec<usize>> = vec![vec![]; self.nodes.len()];
        for e in &self.edges {
            let (s, t) = (index[e.source.as_str()], index[e.target.as_str()]);
            indeg[t] += 1;
            out[s].push(t);
        }
        let mut ready: std::collections::BTreeSet<usize> = indeg
            .iter()
            .enumerate()
            .filter(|(_, d)| **d == 0)
            .map(|(i, _)| i)
            .collect();
        let mut order = Vec::with_capacity(self.nodes.len());
        while let Some(i) = ready.pop_first() {
            order.push(&self.nodes[i]);
            for &t in &out[i] {
                indeg[t] -= 1;
                if indeg[t] == 0 {
                    ready.insert(t);
                }
            }
        }
        order
    }
}

/// Entrada para validar: JSON crudo de nodos, aristas y triggers.
pub fn parse(nodes: &Value, edges: &Value, triggers: &Value) -> Result<Graph, GraphError> {
    let size = nodes.to_string().len() + edges.to_string().len() + triggers.to_string().len();
    if size > MAX_DEFINITION_BYTES {
        return err("la definición del flow es demasiado grande");
    }
    let raw_nodes: Vec<RawNode> = serde_json::from_value(nodes.clone())
        .map_err(|e| GraphError(format!("nodos no válidos: {e}")))?;
    let edges: Vec<Edge> = serde_json::from_value(edges.clone())
        .map_err(|e| GraphError(format!("aristas no válidas: {e}")))?;
    let triggers: Vec<Trigger> = if triggers.is_null() {
        vec![]
    } else {
        serde_json::from_value(triggers.clone())
            .map_err(|e| GraphError(format!("disparadores no válidos: {e}")))?
    };
    let mut nodes = Vec::with_capacity(raw_nodes.len());
    for rn in raw_nodes {
        nodes.push(parse_node(rn)?);
    }
    // Forma canónica de los cron (espacios normalizados, zona por defecto UTC).
    let triggers = triggers
        .into_iter()
        .map(|t| match t {
            Trigger::Cron { config } => {
                let tz = config.timezone.trim();
                Trigger::Cron {
                    config: CronConfig {
                        expression: cron::normalize_expression(&config.expression),
                        timezone: if tz.is_empty() {
                            cron::DEFAULT_TIMEZONE.into()
                        } else {
                            tz.into()
                        },
                    },
                }
            }
            other => other,
        })
        .collect();
    let g = Graph {
        nodes,
        edges,
        triggers,
    };
    validate(&g)?;
    Ok(g)
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= MAX_ID_LEN
        && s.chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':' | '.'))
}

fn check_len(field: &str, v: &Option<String>, max: usize) -> Result<(), GraphError> {
    if let Some(s) = v
        && s.chars().count() > max
    {
        return err(format!("{field}: máximo {max} caracteres"));
    }
    Ok(())
}

fn check_common(
    id: &str,
    label: &Option<String>,
    description: &Option<String>,
) -> Result<(), GraphError> {
    check_len(&format!("nodo {id}: label"), label, MAX_LABEL_LEN)?;
    check_len(
        &format!("nodo {id}: description"),
        description,
        MAX_DESCRIPTION_LEN,
    )
}

fn parse_data<T: serde::de::DeserializeOwned>(id: &str, data: Value) -> Result<T, GraphError> {
    let data = if data.is_null() {
        Value::Object(Map::new())
    } else {
        data
    };
    serde_json::from_value(data).map_err(|e| GraphError(format!("nodo {id}: data no válida: {e}")))
}

/// Valida un camino del contexto (`input.a.b`, `vars.x`, `nodes.<id>.status`, `execution.id`).
pub fn valid_path(path: &str) -> bool {
    if path.is_empty() || path.len() > MAX_PATH_LEN {
        return false;
    }
    let mut segs = path.split('.');
    let Some(root) = segs.next() else {
        return false;
    };
    if !matches!(root, "input" | "vars" | "nodes" | "execution") {
        return false;
    }
    segs.all(|s| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ':'))
    })
}

fn parse_node(rn: RawNode) -> Result<Node, GraphError> {
    let id = rn.id;
    if !valid_id(&id) {
        return err(format!(
            "id de nodo no válido: {:?} (1-{MAX_ID_LEN} caracteres: letras, números, _ - : .)",
            truncate(&id, 40)
        ));
    }
    if rn.data.to_string().len() > MAX_NODE_DATA_BYTES {
        return err(format!("nodo {id}: data demasiado grande"));
    }
    if !rn.data.is_null() && !rn.data.is_object() {
        return err(format!("nodo {id}: data debe ser un objeto"));
    }
    let kind = match rn.node_type.as_str() {
        "start" => {
            let d: StartData = parse_data(&id, rn.data)?;
            check_common(&id, &d.label, &d.description)?;
            NodeKind::Start(d)
        }
        "end" => {
            let d: EndData = parse_data(&id, rn.data)?;
            check_common(&id, &d.label, &d.description)?;
            NodeKind::End(d)
        }
        "set" => {
            let d: SetData = parse_data(&id, rn.data)?;
            check_common(&id, &d.label, &d.description)?;
            if d.values.is_empty() || d.values.len() > MAX_SET_KEYS {
                return err(format!(
                    "nodo {id}: values debe tener 1-{MAX_SET_KEYS} claves"
                ));
            }
            for k in d.values.keys() {
                let ok = k.len() <= 64
                    && k.chars()
                        .next()
                        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
                    && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
                if !ok {
                    return err(format!("nodo {id}: clave no válida {:?}", truncate(k, 40)));
                }
            }
            NodeKind::Set(d)
        }
        "condition" => {
            let d: ConditionData = parse_data(&id, rn.data)?;
            check_common(&id, &d.label, &d.description)?;
            check_len(
                &format!("nodo {id}: trueLabel"),
                &d.true_label,
                MAX_LABEL_LEN,
            )?;
            check_len(
                &format!("nodo {id}: falseLabel"),
                &d.false_label,
                MAX_LABEL_LEN,
            )?;
            if !valid_path(&d.path) {
                return err(format!(
                    "nodo {id}: path no válido (empieza por input, vars, nodes o execution)"
                ));
            }
            match (d.op, &d.value) {
                (ConditionOp::Exists, _) => {}
                (_, None) => return err(format!("nodo {id}: falta value")),
                (ConditionOp::Gt | ConditionOp::Lt, Some(v))
                    if !(v.is_number() || v.is_string()) =>
                {
                    return err(format!("nodo {id}: gt/lt solo comparan números o textos"));
                }
                _ => {}
            }
            NodeKind::Condition(d)
        }
        "delay" => {
            let d: DelayData = parse_data(&id, rn.data)?;
            check_common(&id, &d.label, &d.description)?;
            let secs = d.seconds();
            if secs == 0 || secs > MAX_DELAY_SECS {
                return err(format!(
                    "nodo {id}: la espera debe ser de 1 segundo a 7 días"
                ));
            }
            NodeKind::Delay(d)
        }
        "http_request" => {
            let d: HttpRequestData = parse_data(&id, rn.data)?;
            check_common(&id, &d.label, &d.description)?;
            if d.url.is_empty() || d.url.len() > MAX_URL_LEN {
                return err(format!("nodo {id}: url obligatoria (máx. {MAX_URL_LEN})"));
            }
            let lower = d.url.to_ascii_lowercase();
            if !(lower.starts_with("http://") || lower.starts_with("https://")) {
                return err(format!(
                    "nodo {id}: la url debe empezar por http:// o https://"
                ));
            }
            if let Err(e) = check_url_authority(&d.url) {
                return err(format!("nodo {id}: {e}"));
            }
            if d.headers.len() > MAX_HEADERS {
                return err(format!("nodo {id}: máximo {MAX_HEADERS} cabeceras"));
            }
            for (k, v) in &d.headers {
                if axum::http::HeaderName::from_bytes(k.as_bytes()).is_err() {
                    return err(format!(
                        "nodo {id}: cabecera no válida {:?}",
                        truncate(k, 40)
                    ));
                }
                if super::ssrf::is_forbidden_header(k) {
                    return err(format!("nodo {id}: la cabecera {k} no se puede fijar"));
                }
                let ok = match v {
                    HeaderValue::Plain(v) => {
                        v.len() <= MAX_HEADER_VALUE_LEN && !v.contains(['\r', '\n', '\0'])
                    }
                    HeaderValue::Encrypted(e) => {
                        e.enc.starts_with("enc:v2:")
                            && e.enc.len() <= MAX_ENCRYPTED_HEADER_LEN
                            && e.enc.bytes().all(|b| b.is_ascii_graphic())
                    }
                };
                if !ok {
                    return err(format!("nodo {id}: valor de cabecera {k} no válido"));
                }
            }
            if let Some(t) = d.timeout_secs
                && !(1..=MAX_HTTP_TIMEOUT_SECS).contains(&t)
            {
                return err(format!(
                    "nodo {id}: timeoutSecs debe estar entre 1 y {MAX_HTTP_TIMEOUT_SECS}"
                ));
            }
            if d.retries.unwrap_or(0) > MAX_RETRIES {
                return err(format!("nodo {id}: máximo {MAX_RETRIES} reintentos"));
            }
            NodeKind::HttpRequest(d)
        }
        "human_task" => {
            let d: HumanTaskData = parse_data(&id, rn.data)?;
            check_common(&id, &d.label, &d.description)?;
            check_len(
                &format!("nodo {id}: instructions"),
                &d.instructions,
                MAX_TEXT_LEN,
            )?;
            check_len(
                &format!("nodo {id}: confirmLabel"),
                &d.confirm_label,
                MAX_LABEL_LEN,
            )?;
            if let Some(r) = &d.assignee_role
                && !matches!(r.as_str(), "ADMIN" | "EDITOR")
            {
                return err(format!("nodo {id}: assigneeRole debe ser ADMIN o EDITOR"));
            }
            check_len(
                &format!("nodo {id}: assigneeUserId"),
                &d.assignee_user_id,
                MAX_ID_LEN,
            )?;
            NodeKind::HumanTask(d)
        }
        "note" => {
            let d: NoteData = parse_data(&id, rn.data)?;
            check_common(&id, &d.label, &d.description)?;
            check_len(&format!("nodo {id}: text"), &d.text, MAX_TEXT_LEN)?;
            NodeKind::Note(d)
        }
        other => {
            return err(format!(
                "nodo {id}: tipo desconocido {:?} (válidos: {})",
                truncate(other, 40),
                NODE_TYPES.join(", ")
            ));
        }
    };
    Ok(Node {
        id,
        position: rn.position,
        kind,
    })
}

fn truncate(s: &str, n: usize) -> String {
    s.chars().take(n).collect()
}

fn validate(g: &Graph) -> Result<(), GraphError> {
    if g.nodes.len() > MAX_NODES {
        return err(format!("máximo {MAX_NODES} nodos"));
    }
    if g.edges.len() > MAX_EDGES {
        return err(format!("máximo {MAX_EDGES} aristas"));
    }
    if g.triggers.len() > MAX_TRIGGERS {
        return err(format!("máximo {MAX_TRIGGERS} disparadores"));
    }
    let mut cron_keys = HashSet::new();
    for t in &g.triggers {
        if let Trigger::Cron { config } = t {
            let s = cron::parse(&config.expression, &config.timezone).map_err(GraphError)?;
            if !cron_keys.insert(s.key()) {
                return err(format!("disparador cron repetido: {}", s.expression));
            }
        }
    }
    if cron_keys.len() > MAX_CRON_TRIGGERS {
        return err(format!("máximo {MAX_CRON_TRIGGERS} disparadores cron"));
    }
    let mut ids = HashSet::new();
    for n in &g.nodes {
        if !ids.insert(n.id.as_str()) {
            return err(format!("id de nodo repetido: {}", n.id));
        }
    }
    let starts = g
        .nodes
        .iter()
        .filter(|n| matches!(n.kind, NodeKind::Start(_)))
        .count();
    if starts != 1 {
        return err("el flow debe tener exactamente un nodo start");
    }
    if !g.nodes.iter().any(|n| matches!(n.kind, NodeKind::End(_))) {
        return err("el flow debe tener al menos un nodo end");
    }
    let by_id: HashMap<&str, &Node> = g.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let mut edge_ids = HashSet::new();
    let mut pairs = HashSet::new();
    for e in &g.edges {
        if !valid_id(&e.id) {
            return err(format!("id de arista no válido: {:?}", truncate(&e.id, 40)));
        }
        if !edge_ids.insert(e.id.as_str()) {
            return err(format!("id de arista repetido: {}", e.id));
        }
        check_len(&format!("arista {}: label", e.id), &e.label, MAX_LABEL_LEN)?;
        let (Some(src), Some(dst)) = (by_id.get(e.source.as_str()), by_id.get(e.target.as_str()))
        else {
            return err(format!("la arista {} referencia un nodo inexistente", e.id));
        };
        if e.source == e.target {
            return err(format!("la arista {} une un nodo consigo mismo", e.id));
        }
        if matches!(dst.kind, NodeKind::Start(_)) {
            return err("el nodo start no puede tener aristas de entrada");
        }
        if matches!(src.kind, NodeKind::End(_)) {
            return err("un nodo end no puede tener aristas de salida");
        }
        match (&src.kind, e.source_handle.as_deref()) {
            (NodeKind::Condition(_), Some("true" | "false")) => {}
            (NodeKind::Condition(_), _) => {
                return err(format!(
                    "la arista {} sale de una condición: sourceHandle debe ser \"true\" o \"false\"",
                    e.id
                ));
            }
            (_, None) => {}
            (_, Some(_)) => {
                return err(format!(
                    "la arista {}: sourceHandle solo se usa en nodos condition",
                    e.id
                ));
            }
        }
        if !pairs.insert((
            e.source.as_str(),
            e.target.as_str(),
            e.source_handle.as_deref(),
        )) {
            return err(format!(
                "arista duplicada entre {} y {}",
                e.source, e.target
            ));
        }
    }
    // Sin ciclos.
    if g.topo_order().len() != g.nodes.len() {
        return err("el flow tiene ciclos (debe ser un grafo dirigido acíclico)");
    }
    // Todo nodo ejecutable debe ser alcanzable desde start.
    let start = g.start().id.as_str();
    let mut seen: HashSet<&str> = HashSet::from([start]);
    let mut queue = VecDeque::from([start]);
    while let Some(id) = queue.pop_front() {
        for e in g.edges.iter().filter(|e| e.source == id) {
            if seen.insert(e.target.as_str()) {
                queue.push_back(e.target.as_str());
            }
        }
    }
    for n in &g.nodes {
        if g.is_executable(&n.id) && !seen.contains(n.id.as_str()) {
            return err(format!("el nodo {} no es alcanzable desde start", n.id));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn n(id: &str, t: &str, data: Value) -> Value {
        json!({"id": id, "type": t, "position": {"x": 0, "y": 0}, "data": data})
    }
    fn e(id: &str, s: &str, t: &str) -> Value {
        json!({"id": id, "source": s, "target": t})
    }

    #[test]
    fn minimal_ok_and_canonical() {
        let nodes = json!([
            {"id":"s","type":"start","position":{"x":1,"y":2},"data":{"label":"Inicio"},"measured":{"width":10},"selected":true},
            n("e", "end", json!({}))
        ]);
        let g = parse(&nodes, &json!([e("1", "s", "e")]), &json!([])).unwrap();
        let out = g.nodes_json();
        assert_eq!(
            out[0],
            json!({"id":"s","type":"start","position":{"x":1.0,"y":2.0},"data":{"label":"Inicio"}})
        );
    }

    #[test]
    fn rejects_cycles_missing_start_bad_edges() {
        let nodes = json!([
            n("s", "start", json!({})),
            n("a", "set", json!({"values": {"x": 1}})),
            n("b", "set", json!({"values": {"y": 1}})),
            n("e", "end", json!({}))
        ]);
        let cyc = json!([
            e("1", "s", "a"),
            e("2", "a", "b"),
            e("3", "b", "a"),
            e("4", "b", "e")
        ]);
        assert!(
            parse(&nodes, &cyc, &json!([]))
                .unwrap_err()
                .0
                .contains("ciclos")
        );

        let no_start = json!([
            n("a", "set", json!({"values": {"x": 1}})),
            n("e", "end", json!({}))
        ]);
        assert!(parse(&no_start, &json!([e("1", "a", "e")]), &json!([])).is_err());

        let bad = json!([e("1", "s", "zzz")]);
        assert!(
            parse(&nodes, &bad, &json!([]))
                .unwrap_err()
                .0
                .contains("inexistente")
        );
    }

    #[test]
    fn rejects_unknown_fields_and_types() {
        let nodes = json!([
            n("s", "start", json!({"code": "alert(1)"})),
            n("e", "end", json!({}))
        ]);
        assert!(parse(&nodes, &json!([e("1", "s", "e")]), &json!([])).is_err());
        let nodes = json!([
            n("s", "start", json!({})),
            n("x", "script", json!({})),
            n("e", "end", json!({}))
        ]);
        assert!(
            parse(
                &nodes,
                &json!([e("1", "s", "x"), e("2", "x", "e")]),
                &json!([])
            )
            .is_err()
        );
    }

    #[test]
    fn condition_handles_required() {
        let nodes = json!([
            n("s", "start", json!({})),
            n(
                "c",
                "condition",
                json!({"path": "input.ok", "op": "eq", "value": true})
            ),
            n("e", "end", json!({}))
        ]);
        assert!(
            parse(
                &nodes,
                &json!([e("1", "s", "c"), e("2", "c", "e")]),
                &json!([])
            )
            .is_err()
        );
        let edges =
            json!([e("1", "s", "c"), {"id":"2","source":"c","target":"e","sourceHandle":"true"}]);
        assert!(parse(&nodes, &edges, &json!([])).is_ok());
    }

    #[test]
    fn unreachable_and_limits() {
        let nodes = json!([
            n("s", "start", json!({})),
            n("e", "end", json!({})),
            n("e2", "end", json!({}))
        ]);
        assert!(
            parse(&nodes, &json!([e("1", "s", "e")]), &json!([]))
                .unwrap_err()
                .0
                .contains("alcanzable")
        );
        // nota suelta: OK
        let nodes = json!([
            n("s", "start", json!({})),
            n("e", "end", json!({})),
            n("nt", "note", json!({"text": "hola"}))
        ]);
        assert!(parse(&nodes, &json!([e("1", "s", "e")]), &json!([])).is_ok());
        let delay = json!([
            n("s", "start", json!({})),
            n("d", "delay", json!({"amount": 8, "unit": "days"})),
            n("e", "end", json!({}))
        ]);
        assert!(
            parse(
                &delay,
                &json!([e("1", "s", "d"), e("2", "d", "e")]),
                &json!([])
            )
            .is_err()
        );
        let mut many = vec![n("s", "start", json!({})), n("e", "end", json!({}))];
        for i in 0..MAX_NODES {
            many.push(n(&format!("n{i}"), "note", json!({})));
        }
        assert!(parse(&Value::Array(many), &json!([e("1", "s", "e")]), &json!([])).is_err());
    }

    #[test]
    fn url_authority_is_not_templatable() {
        for bad in [
            "https://{{ input.host }}/x",
            "https://a.example.com{{x}}",
            "https://{{u}}:p@a.example.com/",
            "https://a.example.com:{{ input.port }}/",
            "http://{{h}}?q=1",
            "https://",
        ] {
            assert!(check_url_authority(bad).is_err(), "{bad}");
        }
        for ok in [
            "https://a.example.com/{{ input.p }}",
            "https://a.example.com?x={{ input.q }}",
            "https://a.example.com#{{ input.f }}",
            "https://a.example.com:8443/v1",
        ] {
            assert!(check_url_authority(ok).is_ok(), "{ok}");
        }
    }

    #[test]
    fn triggers_cannot_hold_secrets() {
        let nodes = json!([n("s", "start", json!({})), n("e", "end", json!({}))]);
        let t = json!([{"type": "webhook", "config": {"token": "abc"}}]);
        assert!(parse(&nodes, &json!([e("1", "s", "e")]), &t).is_err());
    }
}
