//! Motor de ejecución de flows.
//!
//! Diseño:
//! - **Cola en PostgreSQL**: una ejecución se reclama con `FOR UPDATE SKIP LOCKED` si está
//!   `PENDING`, o `RUNNING` sin lease vigente, y `run_after <= now()`. Al reclamarla se fija
//!   `locked_by`/`locked_until` (lease, por defecto 60 s).
//! - **Fencing**: toda escritura del worker va en una transacción que empieza renovando el
//!   lease con `WHERE locked_by = <yo> AND status = 'RUNNING'`. Si la ejecución se canceló o
//!   el lease pasó a otro worker, la transacción no hace nada y el worker abandona.
//!   Así dos workers nunca escriben la misma ejecución.
//! - **Versión exacta**: el grafo se carga de `flow_versions` por `(flow_id, flow_version)`
//!   (al encolar se guarda la versión actual si aún no estaba).
//! - **Estado reanudable**: cada nodo deja una fila en `flow_node_executions` (una por intento)
//!   y el contexto `{input, vars, nodes, execution}` se guarda en `flow_executions.context`
//!   en la misma transacción. Tras una pausa (`delay`, `human_task`, espera de reintento) o
//!   una caída, el siguiente worker continúa desde las filas existentes.
//! - **Orden**: topológico y estable desde `start`. Un nodo se ejecuta si alguna arista de
//!   entrada está activa (origen `COMPLETED` y, si el origen es `condition`, su rama coincide);
//!   si ninguna lo está, queda `SKIPPED` (eliminación de caminos muertos).
//! - **Cancelación**: la API marca `CANCELLED`; el worker lo detecta entre nodos (fencing).
//! - **Reparto justo**: tras cada `http_request` (o al agotar [`CLAIM_BUDGET`] de reloj) el
//!   worker suelta la ejecución con `run_after = now()` ([`RunOutcome::Yielded`]) para que
//!   otras ejecuciones listas avancen entre medias; y al reclamar se omiten las
//!   organizaciones que ya tienen [`MAX_RUNNING_PER_ORG`] ejecuciones con lease vigente
//!   (límite aproximado: dos reclamaciones simultáneas pueden superarlo por poco).
//! - **Secretos**: los valores de cabeceras se descifran solo al enviar la petición
//!   (ver `secrets`); en la salida del nodo solo quedan cabeceras de respuesta seguras.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use kimeku_core::crypto::Keyring;

use serde_json::{Map, Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};

use super::graph::{self, ConditionData, ConditionOp, Graph, HttpRequestData, Node, NodeKind};
use super::secrets;
use super::ssrf::{self, HttpPolicy, OutboundRequest};
use super::template;
use crate::activity;

/// Tamaño máximo del contexto de una ejecución.
pub const MAX_CONTEXT_BYTES: usize = 4 * 1024 * 1024;
/// Máximo de pasos por reclamación (salvaguarda; un DAG de 200 nodos necesita menos).
const MAX_STEPS_PER_CLAIM: usize = 2_000;
/// Máximo de reclamaciones de una ejecución (pausas, reintentos, caídas). Evita bucles
/// infinitos con una ejecución que falla siempre por un error interno.
pub const MAX_CLAIMS: i32 = 2_000;
/// Tiempo de reloj máximo de una reclamación antes de ceder el turno.
pub const CLAIM_BUDGET: Duration = Duration::from_secs(30);
/// Ejecuciones con lease vigente por organización (entre todas las instancias).
pub const MAX_RUNNING_PER_ORG: i64 = 2;

/// Opciones del motor.
#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub http_policy: HttpPolicy,
    /// Duración del lease en segundos.
    pub lease_secs: i64,
    /// Base de la espera exponencial entre reintentos (ms): base·2^(intento-1), máx. 5 min.
    pub retry_base_ms: u64,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            http_policy: HttpPolicy::strict(),
            lease_secs: 60,
            retry_base_ms: 1_000,
        }
    }
}

impl EngineOptions {
    /// Opciones para tests: permite el servidor HTTP local y reintentos rápidos.
    #[cfg(feature = "test-support")]
    pub fn for_tests() -> Self {
        Self {
            http_policy: HttpPolicy::allow_loopback_for_tests(),
            lease_secs: 60,
            retry_base_ms: 50,
        }
    }
}

/// Ejecución reclamada por un worker.
#[derive(Debug, Clone)]
pub struct Claimed {
    pub id: String,
    pub org_id: String,
    pub flow_id: String,
    pub flow_version: i32,
    /// Veces que se ha reclamado (incluida esta).
    pub attempts: i32,
}

/// Cómo terminó el trabajo del worker sobre una ejecución.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunOutcome {
    Completed,
    Failed,
    /// Esperando (delay, reintento o tarea humana); se reanudará más tarde.
    Paused,
    /// Cancelada o el lease ya no es de este worker.
    Abandoned,
    /// Cedió el turno (tras una petición HTTP o al agotar el presupuesto de tiempo); vuelve
    /// a la cola lista para continuar.
    Yielded,
}

/// Reclama la siguiente ejecución lista. Registra `execution_started` la primera vez.
pub async fn claim(
    pool: &PgPool,
    worker_id: &str,
    lease_secs: i64,
) -> anyhow::Result<Option<Claimed>> {
    let mut tx = pool.begin().await?;
    let r: anyhow::Result<_> = async {
        let row: Option<(String, String, String, i32, i32, bool)> = sqlx::query_as(
            "WITH c AS (
               SELECT id, started_at FROM flow_executions
               WHERE status IN ('PENDING','RUNNING') AND run_after <= now()
                 AND (locked_until IS NULL OR locked_until < now())
                 AND (SELECT count(*) FROM flow_executions o
                       WHERE o.org_id = flow_executions.org_id AND o.status = 'RUNNING'
                         AND o.locked_until >= now()) < $3
               ORDER BY run_after, id
               LIMIT 1
               FOR UPDATE SKIP LOCKED
             )
             UPDATE flow_executions e
                SET status = 'RUNNING', locked_by = $1,
                    locked_until = now() + make_interval(secs => $2::float8),
                    attempts = e.attempts + 1,
                    started_at = coalesce(e.started_at, now())
               FROM c WHERE e.id = c.id
             RETURNING e.id, e.org_id, e.flow_id, e.flow_version, e.attempts, (c.started_at IS NULL)",
        )
        .bind(worker_id)
        .bind(lease_secs as f64)
        .bind(MAX_RUNNING_PER_ORG)
        .fetch_optional(&mut *tx)
        .await?;
        let Some((id, org_id, flow_id, flow_version, attempts, first)) = row else {
            return Ok(None);
        };
        if first {
            activity::record_system(
                &mut tx,
                &org_id,
                activity::Entry {
                    entity_type: "flow_execution",
                    entity_id: &id,
                    action: "execution_started",
                    before: None,
                    after: Some(json!({"flowId": flow_id, "flowVersion": flow_version})),
                    reason: None,
                },
            )
            .await?;
        }
        Ok(Some(Claimed {
            id,
            org_id,
            flow_id,
            flow_version,
            attempts,
        }))
    }
    .await;
    super::store::finish_tx(tx, r).await
}

/// Última fila de un nodo.
#[derive(Debug, Clone, sqlx::FromRow)]
struct NodeRow {
    id: String,
    node_id: String,
    status: String,
    input: Option<Value>,
    output: Option<Value>,
    attempt: i32,
}

struct Runner<'a> {
    pool: &'a PgPool,
    keyring: &'a Keyring,
    opts: &'a EngineOptions,
    worker_id: &'a str,
    exec: &'a Claimed,
    /// Última fila de cada nodo (se carga una vez por reclamación y se mantiene en memoria).
    rows: Mutex<HashMap<String, NodeRow>>,
}

enum Step {
    Continue,
    /// El nodo terminó y conviene ceder el turno (p. ej. tras una petición HTTP).
    Yield,
    Stop(RunOutcome),
}

/// Ejecuta (o continúa) una ejecución reclamada hasta que termina, se pausa o se pierde el lease.
pub async fn run(
    pool: &PgPool,
    keyring: &Keyring,
    opts: &EngineOptions,
    worker_id: &str,
    exec: &Claimed,
) -> anyhow::Result<RunOutcome> {
    let started = Instant::now();
    let mut r = Runner {
        pool,
        keyring,
        opts,
        worker_id,
        exec,
        rows: Mutex::new(HashMap::new()),
    };
    if exec.attempts > MAX_CLAIMS {
        return r
            .fail_execution(None, "se superó el máximo de reanudaciones")
            .await;
    }
    // Carga la versión exacta.
    let def: Option<(Value, Value, Value)> = sqlx::query_as(
        "SELECT nodes, edges, triggers FROM flow_versions WHERE flow_id = $1 AND version = $2",
    )
    .bind(&exec.flow_id)
    .bind(exec.flow_version)
    .fetch_optional(pool)
    .await?;
    let graph = match def.map(|(n, e, t)| graph::parse(&n, &e, &t)) {
        Some(Ok(g)) => g,
        Some(Err(e)) => {
            return r
                .fail_execution(None, &format!("definición no válida: {e}"))
                .await;
        }
        None => {
            return r
                .fail_execution(None, "no se encontró la versión del flow")
                .await;
        }
    };

    let (input, context): (Option<Value>, Option<Value>) =
        sqlx::query_as("SELECT input, context FROM flow_executions WHERE id = $1")
            .bind(&exec.id)
            .fetch_one(pool)
            .await?;
    let mut ctx = json!({
        "input": input.unwrap_or(Value::Null),
        "vars": {},
        "nodes": {},
        "execution": {
            "id": exec.id,
            "flowId": exec.flow_id,
            "flowVersion": exec.flow_version,
        },
    });
    // Estado guardado (tras una pausa o caída): se superpone a los valores iniciales.
    if let Some(Value::Object(saved)) = context {
        for k in ["vars", "nodes"] {
            if let Some(v @ Value::Object(_)) = saved.get(k) {
                ctx[k] = v.clone();
            }
        }
    }

    r.rows = Mutex::new(r.latest_rows().await?);
    for _ in 0..MAX_STEPS_PER_CLAIM {
        match r.step(&graph, &mut ctx).await? {
            Step::Continue if started.elapsed() < CLAIM_BUDGET => continue,
            Step::Continue | Step::Yield => return r.yield_turn().await,
            Step::Stop(o) => return Ok(o),
        }
    }
    r.fail_execution(None, "se superó el máximo de pasos").await
}

impl Runner<'_> {
    /// Abre una transacción con fencing (renueva el lease). `None` si ya no es nuestra.
    async fn fenced(&self) -> anyhow::Result<Option<Transaction<'static, Postgres>>> {
        let mut tx = self.pool.begin().await?;
        let ok: Option<i32> = sqlx::query_scalar(
            "UPDATE flow_executions
                SET locked_until = now() + make_interval(secs => $3::float8)
              WHERE id = $1 AND locked_by = $2 AND status = 'RUNNING'
              RETURNING 1",
        )
        .bind(&self.exec.id)
        .bind(self.worker_id)
        .bind(self.opts.lease_secs as f64)
        .fetch_optional(&mut *tx)
        .await?;
        if ok.is_none() {
            tx.rollback().await?;
            return Ok(None);
        }
        Ok(Some(tx))
    }

    async fn latest_rows(&self) -> anyhow::Result<HashMap<String, NodeRow>> {
        let rows: Vec<NodeRow> = sqlx::query_as(
            "SELECT DISTINCT ON (node_id) id, node_id, status, input, output, attempt
               FROM flow_node_executions WHERE execution_id = $1
              ORDER BY node_id, attempt DESC, id DESC",
        )
        .bind(&self.exec.id)
        .fetch_all(self.pool)
        .await?;
        Ok(rows.into_iter().map(|r| (r.node_id.clone(), r)).collect())
    }

    /// Suelta el lease y deja la ejecución lista (`run_after = now()`) al final de la cola.
    async fn yield_turn(&self) -> anyhow::Result<RunOutcome> {
        let Some(mut tx) = self.fenced().await? else {
            return Ok(RunOutcome::Abandoned);
        };
        self.reschedule(&mut tx, 0).await?;
        tx.commit().await?;
        Ok(RunOutcome::Yielded)
    }

    fn remember(&self, row: NodeRow) {
        self.rows
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(row.node_id.clone(), row);
    }

    async fn step(&self, g: &Graph, ctx: &mut Value) -> anyhow::Result<Step> {
        let rows = self.rows.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mut next: Option<&Node> = None;
        for n in g.topo_order() {
            if !g.is_executable(&n.id) {
                continue;
            }
            match rows.get(&n.id).map(|r| r.status.as_str()) {
                Some("COMPLETED" | "SKIPPED") => continue,
                _ => {
                    next = Some(n);
                    break;
                }
            }
        }
        let Some(node) = next else {
            return self.complete_execution().await.map(Step::Stop);
        };
        let latest = rows.get(&node.id);
        if latest.is_some_and(|r| r.status == "WAITING_INPUT") {
            // Sigue esperando a una persona: se vuelve a pausar.
            return self.pause_waiting().await.map(Step::Stop);
        }

        // ¿Alguna arista de entrada activa?
        let active = matches!(node.kind, NodeKind::Start(_))
            || g.incoming(&node.id).any(|e| {
                let Some(src) = rows.get(&e.source) else {
                    return false;
                };
                if src.status != "COMPLETED" {
                    return false;
                }
                match g.node(&e.source).map(|n| &n.kind) {
                    Some(NodeKind::Condition(_)) => {
                        let result = src
                            .output
                            .as_ref()
                            .and_then(|o| o.get("result"))
                            .and_then(Value::as_bool)
                            .unwrap_or(false);
                        e.source_handle.as_deref() == Some(if result { "true" } else { "false" })
                    }
                    _ => true,
                }
            });
        if !active {
            return self
                .finish_node(node, None, "SKIPPED", None, Value::Null, None, ctx, None)
                .await;
        }

        match &node.kind {
            NodeKind::Start(_) | NodeKind::Note(_) => {
                self.finish_node(node, None, "COMPLETED", None, Value::Null, None, ctx, None)
                    .await
            }
            NodeKind::Set(d) => {
                let tpl = Value::Object(d.values.clone().into_iter().collect::<Map<_, _>>());
                match template::render_value_limited(&tpl, ctx) {
                    Ok(Value::Object(vals)) => {
                        for (k, v) in &vals {
                            ctx["vars"][k] = v.clone();
                        }
                        self.finish_node(
                            node,
                            None,
                            "COMPLETED",
                            None,
                            Value::Object(vals),
                            None,
                            ctx,
                            None,
                        )
                        .await
                    }
                    Ok(_) => unreachable!("una plantilla objeto produce un objeto"),
                    Err(e) => self.fail_node(node, None, None, 1, &e).await,
                }
            }
            NodeKind::Condition(d) => {
                let actual = template::resolve(ctx, &d.path).cloned();
                let result = evaluate(d, actual.as_ref());
                let input = json!({"path": d.path, "op": d.op, "value": d.value, "actual": actual});
                self.finish_node(
                    node,
                    None,
                    "COMPLETED",
                    Some(input),
                    json!({"result": result}),
                    None,
                    ctx,
                    None,
                )
                .await
            }
            NodeKind::End(d) => {
                let out = match &d.output {
                    Some(t) => match template::render_value_limited(t, ctx) {
                        Ok(v) => v,
                        Err(e) => return self.fail_node(node, None, None, 1, &e).await,
                    },
                    None => Value::Null,
                };
                self.finish_node(
                    node,
                    None,
                    "COMPLETED",
                    None,
                    out.clone(),
                    None,
                    ctx,
                    Some(out),
                )
                .await
            }
            NodeKind::Delay(d) => self.delay(node, d.seconds(), latest, ctx).await,
            NodeKind::HumanTask(d) => {
                let Some(mut tx) = self.fenced().await? else {
                    return Ok(Step::Stop(RunOutcome::Abandoned));
                };
                let input = json!({
                    "instructions": d.instructions,
                    "confirmLabel": d.confirm_label,
                    "assigneeRole": d.assignee_role,
                    "assigneeUserId": d.assignee_user_id,
                });
                sqlx::query(
                    "INSERT INTO flow_node_executions (execution_id, node_id, node_type, status, input, attempt, started_at)
                     VALUES ($1, $2, 'human_task', 'WAITING_INPUT', $3, 1, now())",
                )
                .bind(&self.exec.id)
                .bind(&node.id)
                .bind(&input)
                .execute(&mut *tx)
                .await?;
                self.save_context(&mut tx, ctx).await?;
                sqlx::query(
                    "UPDATE flow_executions SET status = 'WAITING_INPUT', locked_by = NULL, locked_until = NULL
                     WHERE id = $1",
                )
                .bind(&self.exec.id)
                .execute(&mut *tx)
                .await?;
                tx.commit().await?;
                Ok(Step::Stop(RunOutcome::Paused))
            }
            NodeKind::HttpRequest(d) => self.http(node, d, latest, ctx).await,
        }
    }

    async fn save_context(&self, tx: &mut PgConnection, ctx: &Value) -> anyhow::Result<()> {
        sqlx::query("UPDATE flow_executions SET context = $2 WHERE id = $1")
            .bind(&self.exec.id)
            .bind(ctx)
            .execute(tx)
            .await?;
        Ok(())
    }

    /// Registra el resultado de un nodo (fila nueva o actualiza `row_id`) y el contexto.
    #[allow(clippy::too_many_arguments)]
    async fn finish_node(
        &self,
        node: &Node,
        row_id: Option<&str>,
        status: &str,
        input: Option<Value>,
        output: Value,
        attempt: Option<i32>,
        ctx: &mut Value,
        execution_output: Option<Value>,
    ) -> anyhow::Result<Step> {
        if status == "COMPLETED" {
            ctx["nodes"][&node.id] = output.clone();
            if ctx.to_string().len() > MAX_CONTEXT_BYTES {
                return self
                    .fail_node(
                        node,
                        row_id,
                        input,
                        attempt.unwrap_or(1),
                        "el contexto de la ejecución supera 4 MiB",
                    )
                    .await;
            }
        }
        let Some(mut tx) = self.fenced().await? else {
            return Ok(Step::Stop(RunOutcome::Abandoned));
        };
        let output = (status == "COMPLETED").then_some(output);
        let id: String = match row_id {
            Some(id) => {
                sqlx::query(
                    "UPDATE flow_node_executions SET status = $2, output = $3, finished_at = now() WHERE id = $1",
                )
                .bind(id)
                .bind(status)
                .bind(&output)
                .execute(&mut *tx)
                .await?;
                id.to_string()
            }
            None => {
                sqlx::query_scalar(
                    "INSERT INTO flow_node_executions
                       (execution_id, node_id, node_type, status, input, output, attempt, started_at, finished_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, now(), now()) RETURNING id",
                )
                .bind(&self.exec.id)
                .bind(&node.id)
                .bind(node.kind.type_name())
                .bind(status)
                .bind(&input)
                .bind(&output)
                .bind(attempt.unwrap_or(1))
                .fetch_one(&mut *tx)
                .await?
            }
        };
        self.save_context(&mut tx, ctx).await?;
        if let Some(out) = execution_output {
            sqlx::query("UPDATE flow_executions SET output = $2 WHERE id = $1")
                .bind(&self.exec.id)
                .bind(&out)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.remember(NodeRow {
            id,
            node_id: node.id.clone(),
            status: status.to_string(),
            input,
            output,
            attempt: attempt.unwrap_or(1),
        });
        Ok(Step::Continue)
    }

    /// Marca el nodo como fallido y la ejecución como `FAILED`.
    async fn fail_node(
        &self,
        node: &Node,
        row_id: Option<&str>,
        input: Option<Value>,
        attempt: i32,
        error: &str,
    ) -> anyhow::Result<Step> {
        let Some(mut tx) = self.fenced().await? else {
            return Ok(Step::Stop(RunOutcome::Abandoned));
        };
        match row_id {
            Some(id) => {
                sqlx::query(
                    "UPDATE flow_node_executions SET status = 'FAILED', error = $2, finished_at = now() WHERE id = $1",
                )
                .bind(id)
                .bind(error)
                .execute(&mut *tx)
                .await?;
            }
            None => {
                sqlx::query(
                    "INSERT INTO flow_node_executions
                       (execution_id, node_id, node_type, status, input, error, attempt, started_at, finished_at)
                     VALUES ($1, $2, $3, 'FAILED', $4, $5, $6, now(), now())",
                )
                .bind(&self.exec.id)
                .bind(&node.id)
                .bind(node.kind.type_name())
                .bind(&input)
                .bind(error)
                .bind(attempt)
                .execute(&mut *tx)
                .await?;
            }
        }
        self.mark_failed(&mut tx, &format!("nodo {}: {error}", node.id))
            .await?;
        tx.commit().await?;
        Ok(Step::Stop(RunOutcome::Failed))
    }

    async fn mark_failed(&self, tx: &mut PgConnection, error: &str) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE flow_executions SET status = 'FAILED', error = $2, finished_at = now(),
                    locked_by = NULL, locked_until = NULL
              WHERE id = $1",
        )
        .bind(&self.exec.id)
        .bind(error)
        .execute(&mut *tx)
        .await?;
        activity::record_system(
            tx,
            &self.exec.org_id,
            activity::Entry {
                entity_type: "flow_execution",
                entity_id: &self.exec.id,
                action: "execution_failed",
                before: None,
                after: Some(json!({"flowId": self.exec.flow_id, "error": error})),
                reason: None,
            },
        )
        .await?;
        Ok(())
    }

    async fn fail_execution(
        &self,
        _node: Option<&Node>,
        error: &str,
    ) -> anyhow::Result<RunOutcome> {
        let Some(mut tx) = self.fenced().await? else {
            return Ok(RunOutcome::Abandoned);
        };
        self.mark_failed(&mut tx, error).await?;
        tx.commit().await?;
        Ok(RunOutcome::Failed)
    }

    async fn complete_execution(&self) -> anyhow::Result<RunOutcome> {
        let Some(mut tx) = self.fenced().await? else {
            return Ok(RunOutcome::Abandoned);
        };
        sqlx::query(
            "UPDATE flow_executions SET status = 'COMPLETED', finished_at = now(),
                    locked_by = NULL, locked_until = NULL
              WHERE id = $1",
        )
        .bind(&self.exec.id)
        .execute(&mut *tx)
        .await?;
        activity::record_system(
            &mut tx,
            &self.exec.org_id,
            activity::Entry {
                entity_type: "flow_execution",
                entity_id: &self.exec.id,
                action: "execution_completed",
                before: None,
                after: Some(json!({"flowId": self.exec.flow_id})),
                reason: None,
            },
        )
        .await?;
        tx.commit().await?;
        Ok(RunOutcome::Completed)
    }

    async fn pause_waiting(&self) -> anyhow::Result<RunOutcome> {
        let Some(mut tx) = self.fenced().await? else {
            return Ok(RunOutcome::Abandoned);
        };
        sqlx::query(
            "UPDATE flow_executions SET status = 'WAITING_INPUT', locked_by = NULL, locked_until = NULL
             WHERE id = $1",
        )
        .bind(&self.exec.id)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(RunOutcome::Paused)
    }

    /// Suelta el lease y reprograma la ejecución para dentro de `ms` milisegundos.
    async fn reschedule(&self, tx: &mut PgConnection, ms: i64) -> anyhow::Result<()> {
        sqlx::query(
            "UPDATE flow_executions
                SET run_after = now() + make_interval(secs => $2::float8 / 1000.0),
                    locked_by = NULL, locked_until = NULL
              WHERE id = $1",
        )
        .bind(&self.exec.id)
        .bind(ms as f64)
        .execute(tx)
        .await?;
        Ok(())
    }

    async fn db_now_ms(&self) -> anyhow::Result<i64> {
        Ok(
            sqlx::query_scalar("SELECT (extract(epoch FROM clock_timestamp()) * 1000)::bigint")
                .fetch_one(self.pool)
                .await?,
        )
    }

    async fn delay(
        &self,
        node: &Node,
        seconds: u64,
        latest: Option<&NodeRow>,
        ctx: &mut Value,
    ) -> anyhow::Result<Step> {
        let now = self.db_now_ms().await?;
        if let Some(row) = latest.filter(|r| r.status == "RUNNING") {
            let resume = row
                .input
                .as_ref()
                .and_then(|i| i.get("resumeAtMs"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            if now >= resume {
                let row_id = row.id.clone();
                return self
                    .finish_node(
                        node,
                        Some(&row_id),
                        "COMPLETED",
                        None,
                        json!({"waitedSeconds": seconds}),
                        None,
                        ctx,
                        None,
                    )
                    .await;
            }
            let Some(mut tx) = self.fenced().await? else {
                return Ok(Step::Stop(RunOutcome::Abandoned));
            };
            self.reschedule(&mut tx, resume - now).await?;
            tx.commit().await?;
            return Ok(Step::Stop(RunOutcome::Paused));
        }
        let ms = (seconds as i64).saturating_mul(1000);
        let resume = now + ms;
        let Some(mut tx) = self.fenced().await? else {
            return Ok(Step::Stop(RunOutcome::Abandoned));
        };
        sqlx::query(
            concat!(
                "INSERT INTO flow_node_executions (execution_id, node_id, node_type, status, input, attempt, started_at)
                 VALUES ($1, $2, 'delay', 'RUNNING',
                         jsonb_build_object('seconds', $3::bigint, 'resumeAtMs', $4::bigint,
                           'resumeAt', ",
                super::ts!("to_timestamp($4::float8 / 1000.0)"),
                "), 1, now())"
            ),
        )
        .bind(&self.exec.id)
        .bind(&node.id)
        .bind(seconds as i64)
        .bind(resume)
        .execute(&mut *tx)
        .await?;
        self.save_context(&mut tx, ctx).await?;
        self.reschedule(&mut tx, ms).await?;
        tx.commit().await?;
        Ok(Step::Stop(RunOutcome::Paused))
    }

    async fn http(
        &self,
        node: &Node,
        d: &HttpRequestData,
        latest: Option<&NodeRow>,
        ctx: &mut Value,
    ) -> anyhow::Result<Step> {
        let max_attempts = i32::from(d.retries.unwrap_or(0)) + 1;
        // Intento anterior interrumpido (caída del worker): cuenta como fallido.
        let mut attempt = 1;
        if let Some(row) = latest {
            attempt = row.attempt + 1;
            if row.status == "RUNNING" {
                let Some(mut tx) = self.fenced().await? else {
                    return Ok(Step::Stop(RunOutcome::Abandoned));
                };
                sqlx::query(
                    "UPDATE flow_node_executions SET status = 'FAILED', error = 'intento interrumpido', finished_at = now()
                     WHERE id = $1",
                )
                .bind(&row.id)
                .execute(&mut *tx)
                .await?;
                if row.attempt >= max_attempts {
                    self.mark_failed(&mut tx, &format!("nodo {}: intento interrumpido", node.id))
                        .await?;
                    tx.commit().await?;
                    return Ok(Step::Stop(RunOutcome::Failed));
                }
                tx.commit().await?;
            } else if row.attempt >= max_attempts {
                // No debería ocurrir (el fallo final ya marca la ejecución), pero por si acaso.
                return self
                    .fail_execution(Some(node), &format!("nodo {}: sin más reintentos", node.id))
                    .await
                    .map(Step::Stop);
            }
        }

        // Renderiza la petición.
        let url = template::render_url(&d.url, ctx);
        let mut headers = Vec::with_capacity(d.headers.len());
        for (k, v) in &d.headers {
            // Se descifra justo antes de enviar; el valor no se registra en ningún sitio.
            let raw = match secrets::reveal(self.keyring, v) {
                Ok(raw) => raw,
                Err(e) => return self.fail_node(node, None, None, attempt, &e).await,
            };
            headers.push((k.clone(), template::render_str(&raw, ctx)));
        }
        let body = match &d.body {
            Some(b) => match template::render_value_limited(b, ctx) {
                Ok(v) => Some(v),
                Err(e) => return self.fail_node(node, None, None, attempt, &e).await,
            },
            None => None,
        };
        let method = match d.method {
            graph::HttpMethod::Get => reqwest::Method::GET,
            graph::HttpMethod::Post => reqwest::Method::POST,
            graph::HttpMethod::Put => reqwest::Method::PUT,
            graph::HttpMethod::Patch => reqwest::Method::PATCH,
            graph::HttpMethod::Delete => reqwest::Method::DELETE,
        };
        // En el registro NO se guardan los valores de las cabeceras (pueden llevar secretos).
        let input = json!({
            "method": method.as_str(),
            "url": url,
            "headerNames": headers.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>(),
            "body": body,
        });

        // 1) Registra el intento (visible si el worker cae a mitad).
        let row_id: String = {
            let Some(mut tx) = self.fenced().await? else {
                return Ok(Step::Stop(RunOutcome::Abandoned));
            };
            let id: String = sqlx::query_scalar(
                "INSERT INTO flow_node_executions (execution_id, node_id, node_type, status, input, attempt, started_at)
                 VALUES ($1, $2, 'http_request', 'RUNNING', $3, $4, now()) RETURNING id",
            )
            .bind(&self.exec.id)
            .bind(&node.id)
            .bind(&input)
            .bind(attempt)
            .fetch_one(&mut *tx)
            .await?;
            tx.commit().await?;
            id
        };

        // 2) Petición (fuera de transacción).
        let timeout = Duration::from_secs(
            d.timeout_secs
                .unwrap_or(graph::MAX_HTTP_TIMEOUT_SECS)
                .min(graph::MAX_HTTP_TIMEOUT_SECS),
        );
        let result = ssrf::send(
            OutboundRequest {
                method,
                url,
                headers,
                body,
                timeout,
            },
            self.opts.http_policy,
        )
        .await;
        let result = match result {
            Ok(resp) => {
                // Solo cabeceras de respuesta seguras (nada de `Set-Cookie` ni similares).
                let headers = secrets::safe_response_headers(&Value::Object(resp.headers));
                let out = json!({"status": resp.status, "headers": headers, "body": resp.body});
                if resp.status >= 400 {
                    Err((format!("respuesta HTTP {}", resp.status), Some(out)))
                } else {
                    Ok(out)
                }
            }
            Err(e) => Err((e, None)),
        };

        // 3) Resultado.
        match result {
            Ok(out) => {
                let step = self
                    .finish_node(
                        node,
                        Some(&row_id),
                        "COMPLETED",
                        None,
                        out,
                        Some(attempt),
                        ctx,
                        None,
                    )
                    .await?;
                // Tras una petición HTTP se cede el turno a otras ejecuciones.
                Ok(match step {
                    Step::Continue => Step::Yield,
                    other => other,
                })
            }
            Err((error, out)) => {
                let Some(mut tx) = self.fenced().await? else {
                    return Ok(Step::Stop(RunOutcome::Abandoned));
                };
                sqlx::query(
                    "UPDATE flow_node_executions SET status = 'FAILED', error = $2, output = $3, finished_at = now()
                     WHERE id = $1",
                )
                .bind(&row_id)
                .bind(&error)
                .bind(&out)
                .execute(&mut *tx)
                .await?;
                if attempt < max_attempts {
                    let backoff = self
                        .opts
                        .retry_base_ms
                        .saturating_mul(1u64 << (attempt - 1).clamp(0, 16))
                        .min(300_000);
                    self.reschedule(&mut tx, backoff as i64).await?;
                    tx.commit().await?;
                    return Ok(Step::Stop(RunOutcome::Paused));
                }
                self.mark_failed(&mut tx, &format!("nodo {}: {error}", node.id))
                    .await?;
                tx.commit().await?;
                Ok(Step::Stop(RunOutcome::Failed))
            }
        }
    }
}

fn as_f64(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// Evalúa una condición (sin expresiones: comparación de un valor con un literal).
pub fn evaluate(d: &ConditionData, actual: Option<&Value>) -> bool {
    let actual = actual.unwrap_or(&Value::Null);
    let lit = d.value.as_ref().unwrap_or(&Value::Null);
    match d.op {
        ConditionOp::Exists => !actual.is_null(),
        ConditionOp::Eq => json_eq(actual, lit),
        ConditionOp::Ne => !json_eq(actual, lit),
        ConditionOp::Gt | ConditionOp::Lt => {
            let ord = match (actual, lit) {
                (Value::String(a), Value::String(b)) => Some(a.cmp(b)),
                _ => match (as_f64(actual), as_f64(lit)) {
                    (Some(a), Some(b)) => a.partial_cmp(&b),
                    _ => None,
                },
            };
            matches!(
                (d.op, ord),
                (ConditionOp::Gt, Some(std::cmp::Ordering::Greater))
                    | (ConditionOp::Lt, Some(std::cmp::Ordering::Less))
            )
        }
        ConditionOp::Contains => match (actual, lit) {
            (Value::String(a), Value::String(b)) => a.contains(b.as_str()),
            (Value::Array(a), x) => a.iter().any(|v| json_eq(v, x)),
            (Value::Object(o), Value::String(k)) => o.contains_key(k),
            _ => false,
        },
    }
}

/// Igualdad JSON con números comparados por valor (1 == 1.0).
fn json_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cond(op: ConditionOp, value: Value) -> ConditionData {
        ConditionData {
            label: None,
            description: None,
            path: "input.x".into(),
            op,
            value: Some(value),
            true_label: None,
            false_label: None,
        }
    }

    #[test]
    fn condition_ops() {
        assert!(evaluate(
            &cond(ConditionOp::Eq, json!(1)),
            Some(&json!(1.0))
        ));
        assert!(evaluate(
            &cond(ConditionOp::Ne, json!("a")),
            Some(&json!("b"))
        ));
        assert!(evaluate(&cond(ConditionOp::Gt, json!(5)), Some(&json!(6))));
        assert!(!evaluate(
            &cond(ConditionOp::Gt, json!(5)),
            Some(&json!("6"))
        ));
        assert!(evaluate(
            &cond(ConditionOp::Lt, json!("b")),
            Some(&json!("a"))
        ));
        assert!(evaluate(
            &cond(ConditionOp::Contains, json!("ol")),
            Some(&json!("hola"))
        ));
        assert!(evaluate(
            &cond(ConditionOp::Contains, json!(2)),
            Some(&json!([1, 2]))
        ));
        assert!(evaluate(
            &cond(ConditionOp::Exists, Value::Null),
            Some(&json!(0))
        ));
        assert!(!evaluate(&cond(ConditionOp::Exists, Value::Null), None));
    }
}
