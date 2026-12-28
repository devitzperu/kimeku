/**
 * Modelo de los flows: tipos de nodo, datos por tipo (validados con zod),
 * serialización a JSON compatible con @xyflow/react ({nodes, edges}) y validación del grafo.
 * Sin dependencias de React: se usa también en tests.
 */
import * as z from "zod/mini"

export const NODE_TYPES = ["start", "end", "set", "condition", "delay", "http_request", "human_task", "note"] as const
export type FlowNodeType = (typeof NODE_TYPES)[number]

export function isFlowNodeType(t: unknown): t is FlowNodeType {
  return typeof t === "string" && (NODE_TYPES as readonly string[]).includes(t)
}

// ── Datos por tipo (zod/mini: misma API de validación de zod 4, menos peso) ──

const text = (max: number) => z.string().check(z.maxLength(max, { error: `Máximo ${max} caracteres` }))
const required = (max: number, error: string) => z.string().check(z.minLength(1, { error }), z.maxLength(max))
const int = (min: number, max: number) => z.int().check(z.gte(min, { error: `Mínimo ${min}` }), z.lte(max, { error: `Máximo ${max}` }))

const base = { label: z._default(text(120), ""), description: z.optional(text(2000)) }

const jsonText = z.optional(
  text(20_000).check(
    z.refine(
      (v) => {
        if (!v.trim()) return true
        try {
          JSON.parse(v)
          return true
        } catch {
          return false
        }
      },
      { error: "JSON no válido" },
    ),
  ),
)

/** Marcador del servidor para un valor de cabecera guardado (cifrado) que no se devuelve. */
export const REDACTED = "••••••"

const headerName = /^[!#$%&'*+.^_`|~0-9A-Za-z-]+$/
const setKey = /^[A-Za-z_][A-Za-z0-9_]{0,63}$/
const ctxPath = /^(input|vars|nodes|execution)(\.[^.\s]+)*$/
const UNIT_SECONDS = { seconds: 1, minutes: 60, hours: 3600, days: 86_400 } as const
const MAX_DELAY = 7 * 86_400

/** Máximo de disparadores cron por flow (igual que el servidor). */
export const MAX_CRON_TRIGGERS = 10

/** Programación cron de un flow: `{type:"cron", config:{expression, timezone}}` en el servidor. */
export type CronScheduleRow = { expression: string; timezone: string }

const CRON_ALIASES = new Set(["@yearly", "@annually", "@monthly", "@weekly", "@daily", "@midnight", "@hourly"])

/** Comprobación rápida de forma (la validación real la hace el servidor). */
export function looksLikeCron(expr: string): boolean {
  const e = expr.trim().replace(/\s+/g, " ")
  if (e.startsWith("@")) return CRON_ALIASES.has(e.toLowerCase())
  return e.split(" ").length === 5
}

/** Fila de cabecera en el editor. `secret`: valor guardado en el servidor (se envía `REDACTED` para conservarlo). */
export type HeaderRow = { name: string; value: string; secret?: boolean }

export const nodeDataSchemas = {
  start: z
    .object({
      ...base,
      trigger: z._default(z.enum(["manual", "webhook", "schedule"]), "manual"),
      schedules: z.optional(
        z
          .array(
            z.object({
              expression: required(120, "Falta la expresión cron").check(
                z.refine(looksLikeCron, { error: "La expresión cron tiene 5 campos: minuto hora día mes día-semana (sin segundos)" }),
              ),
              timezone: z._default(text(64), "UTC"),
            }),
          )
          .check(z.maxLength(MAX_CRON_TRIGGERS, { error: `Máximo ${MAX_CRON_TRIGGERS} programaciones` })),
      ),
    })
    .check(
      z.refine((d) => d.trigger !== "schedule" || (d.schedules?.length ?? 0) > 0, { error: "Añade al menos una programación" }),
    ),
  end: z.object({ ...base, output: jsonText }),
  set: z.object({
    ...base,
    assignments: z
      .array(
        z.object({
          key: required(64, "Falta el nombre").check(z.regex(setKey, { error: "Nombre de variable no válido (letras, números y _)" })),
          value: text(5000),
        }),
      )
      .check(z.minLength(1, { error: "Añade al menos una variable" }), z.maxLength(50, { error: "Máximo 50 variables" })),
  }),
  condition: z
    .object({
      ...base,
      path: required(300, "Falta el dato a comparar").check(z.regex(ctxPath, { error: "El dato empieza por input, vars, nodes o execution" })),
      op: z._default(z.enum(["eq", "ne", "gt", "lt", "contains", "exists"]), "eq"),
      value: z.optional(text(2000)),
      trueLabel: z._default(text(40), "Sí"),
      falseLabel: z._default(text(40), "No"),
    })
    .check(z.refine((d) => d.op === "exists" || (d.value ?? "").trim() !== "", { error: "Falta el valor con el que comparar" })),
  delay: z
    .object({
      ...base,
      amount: z._default(int(1, 1_000_000), 60),
      unit: z._default(z.enum(["seconds", "minutes", "hours", "days"]), "seconds"),
    })
    .check(
      z.refine((d) => (d.amount ?? 60) * UNIT_SECONDS[d.unit ?? "seconds"] <= MAX_DELAY, { error: "La espera máxima es de 7 días" }),
    ),
  http_request: z.object({
    ...base,
    method: z._default(z.enum(["GET", "POST", "PUT", "PATCH", "DELETE"]), "GET"),
    url: required(2048, "Falta la URL").check(
      z.refine((u) => /^https?:\/\//i.test(u), { error: "Debe empezar por http:// o https://" }),
      z.refine((u) => !/^https?:\/\/[^/?#]*\{\{/i.test(u), { error: "El host no puede llevar plantillas {{…}}" }),
    ),
    headers: z._default(
      z
        .array(
          z.object({
            name: required(200, "Falta el nombre de la cabecera").check(z.regex(headerName, { error: "Nombre de cabecera no válido" })),
            value: text(4096),
            secret: z.optional(z.boolean()),
          }),
        )
        .check(z.maxLength(30, { error: "Máximo 30 cabeceras" })),
      [],
    ),
    body: jsonText,
    timeoutSecs: z._default(int(1, 30), 30),
    retries: z.optional(int(0, 5)),
  }),
  human_task: z.object({
    ...base,
    instructions: z.optional(text(20_000)),
    confirmLabel: z._default(text(40), "Continuar"),
    assigneeRole: z.optional(z.enum(["ADMIN", "EDITOR"])),
    assigneeUserId: z.optional(text(100)),
  }),
  note: z.object({ ...base, text: z._default(text(20_000), "") }),
} satisfies Record<FlowNodeType, z.ZodMiniType>

export type FlowNodeData<T extends FlowNodeType = FlowNodeType> = z.input<(typeof nodeDataSchemas)[T]> & Record<string, unknown>

export const NODE_LABELS: Record<FlowNodeType, string> = {
  start: "Inicio",
  end: "Fin",
  set: "Asignar datos",
  condition: "Condición",
  delay: "Espera",
  http_request: "Petición HTTP",
  human_task: "Tarea humana",
  note: "Nota",
}

export function defaultData(type: FlowNodeType): FlowNodeData {
  switch (type) {
    case "start":
      return { label: NODE_LABELS.start, trigger: "manual" }
    case "end":
      return { label: NODE_LABELS.end }
    case "set":
      return { label: NODE_LABELS.set, assignments: [{ key: "", value: "" }] }
    case "condition":
      return { label: NODE_LABELS.condition, path: "", op: "eq", value: "", trueLabel: "Sí", falseLabel: "No" }
    case "delay":
      return { label: NODE_LABELS.delay, amount: 60, unit: "seconds" }
    case "http_request":
      return { label: NODE_LABELS.http_request, method: "GET", url: "", headers: [], timeoutSecs: 30 }
    case "human_task":
      return { label: NODE_LABELS.human_task, confirmLabel: "Continuar" }
    case "note":
      return { label: NODE_LABELS.note, text: "" }
  }
}

/** Qué conectores tiene cada tipo. `condition` tiene dos salidas: `true` y `false`. */
export function handlesFor(type: FlowNodeType): { target: boolean; sources: string[] } {
  switch (type) {
    case "start":
      return { target: false, sources: ["out"] }
    case "end":
      return { target: true, sources: [] }
    case "condition":
      return { target: true, sources: ["true", "false"] }
    case "note":
      return { target: false, sources: [] }
    default:
      return { target: true, sources: ["out"] }
  }
}

// ── JSON del grafo ─────────────────────────────────────────────────────

export type FlowNodeJson = {
  id: string
  type: FlowNodeType
  position: { x: number; y: number }
  data: FlowNodeData
}

export type FlowEdgeJson = {
  id: string
  source: string
  target: string
  sourceHandle?: string | null
  targetHandle?: string | null
  label?: string
}

export type FlowGraph = { nodes: FlowNodeJson[]; edges: FlowEdgeJson[] }

type LooseNode = { id: string; type?: string; position: { x: number; y: number }; data?: Record<string, unknown> }
type LooseEdge = {
  id: string
  source: string
  target: string
  sourceHandle?: string | null
  targetHandle?: string | null
  label?: unknown
}

const round = (n: number) => Math.round(n * 100) / 100
const toNumber = (v: unknown) => (typeof v === "number" && Number.isFinite(v) ? v : Number(v) || 0)

/**
 * Convierte el estado de React Flow al JSON que se guarda: quita campos internos
 * (`selected`, `measured`, `dragging`…) y redondea posiciones. El resultado se puede
 * volver a pasar a `<ReactFlow nodes edges>` tal cual.
 */
export function toFlowJson(nodes: LooseNode[], edges: LooseEdge[]): FlowGraph {
  const ids = new Set(nodes.map((n) => n.id))
  return {
    nodes: nodes.map((n) => {
      const type = isFlowNodeType(n.type) ? n.type : "note"
      return {
        id: n.id,
        type,
        position: { x: round(n.position.x), y: round(n.position.y) },
        data: { ...n.data },
      }
    }),
    edges: edges
      .filter((e) => ids.has(e.source) && ids.has(e.target))
      .map((e) => {
        const out: FlowEdgeJson = { id: e.id, source: e.source, target: e.target }
        if (e.sourceHandle) out.sourceHandle = e.sourceHandle
        if (e.targetHandle) out.targetHandle = e.targetHandle
        if (typeof e.label === "string" && e.label) out.label = e.label
        return out
      }),
  }
}

// ── Validación ─────────────────────────────────────────────────────────

export type FlowIssue = { level: "error" | "warning"; message: string; nodeId?: string }

export function validateNodeData(type: FlowNodeType, data: unknown): string[] {
  const res = nodeDataSchemas[type].safeParse(data)
  return res.success ? [] : res.error.issues.map((i) => i.message)
}

export function validateFlow(graph: FlowGraph): FlowIssue[] {
  const issues: FlowIssue[] = []
  const starts = graph.nodes.filter((n) => n.type === "start")
  if (starts.length === 0) issues.push({ level: "error", message: "El flujo necesita un nodo de inicio" })
  if (starts.length > 1) issues.push({ level: "error", message: "Solo puede haber un nodo de inicio" })
  if (!graph.nodes.some((n) => n.type === "end")) issues.push({ level: "error", message: "El flujo necesita al menos un nodo de fin" })

  const outgoing = new Map<string, FlowEdgeJson[]>()
  const incoming = new Map<string, number>()
  for (const e of graph.edges) {
    outgoing.set(e.source, [...(outgoing.get(e.source) ?? []), e])
    incoming.set(e.target, (incoming.get(e.target) ?? 0) + 1)
  }
  for (const n of graph.nodes) {
    const name = n.data.label || NODE_LABELS[n.type]
    for (const msg of validateNodeData(n.type, n.data)) issues.push({ level: "error", message: `${name}: ${msg}`, nodeId: n.id })
    if (n.type === "note") continue
    if (n.type === "condition") {
      const handles = new Set((outgoing.get(n.id) ?? []).map((e) => e.sourceHandle))
      if (!handles.has("true") || !handles.has("false"))
        issues.push({ level: "warning", message: `${name}: conecta las dos ramas (Sí y No)`, nodeId: n.id })
    }
    if (n.type !== "start" && !incoming.get(n.id))
      issues.push({ level: "error", message: `${name}: no tiene entradas (no se alcanza desde el inicio)`, nodeId: n.id })
    if (n.type !== "end" && !(outgoing.get(n.id)?.length))
      issues.push({ level: "warning", message: `${name}: no tiene salidas`, nodeId: n.id })
  }
  return issues
}

export function newNodeId(type: FlowNodeType): string {
  return `${type}_${crypto.randomUUID().slice(0, 8)}`
}

// ── Conversión con el formato del servidor ─────────────────────────────
//
// El servidor valida `data` por tipo con campos estrictos (ver `crates/kimeku-server/src/domain/flows/graph.rs`):
// - start: {label, description}; el disparador va en `triggers` del flow.
// - end.output, set.values, condition.value y http_request.body son JSON (el editor los maneja como texto).
// - http_request.headers es un objeto `{nombre: valor}`; los valores guardados vuelven como `REDACTED`
//   junto con `secretHeaders`, y reenviar `REDACTED` conserva el valor cifrado.
// - `sourceHandle` solo se admite en aristas que salen de una condición.

export type ServerFlowGraph = { nodes: Record<string, unknown>[]; edges: Record<string, unknown>[]; triggers: Record<string, unknown>[] }

const str = (v: unknown): string | undefined => (typeof v === "string" ? v : undefined)
const numOr = (v: unknown, d?: number): number | undefined => (typeof v === "number" && Number.isFinite(v) ? v : d)
const dropEmpty = (o: Record<string, unknown>) => {
  for (const k of Object.keys(o)) if (o[k] === undefined || o[k] === null || o[k] === "") delete o[k]
  return o
}

/** JSON → texto para el editor (cadena tal cual). */
function jsonToText(v: unknown): string | undefined {
  if (v === undefined || v === null) return undefined
  return typeof v === "string" ? v : JSON.stringify(v, null, 2)
}
/** Texto del editor → JSON: si es JSON válido se envía como tal; si no, como cadena (plantilla). */
export function textToJson(t: string | undefined): unknown {
  if (t === undefined || t.trim() === "") return undefined
  const s = t.trim()
  if (/^[[{"]|^-?\d|^(true|false|null)$/.test(s)) {
    try {
      return JSON.parse(s)
    } catch {
      return t
    }
  }
  return t
}

type StartTrigger = { type: "manual" | "webhook" | "schedule"; schedules: CronScheduleRow[] }

function nodeFromServer(raw: Record<string, unknown>, trigger: StartTrigger): FlowNodeJson {
  const type = isFlowNodeType(raw.type) ? raw.type : "note"
  const d = (raw.data && typeof raw.data === "object" ? raw.data : {}) as Record<string, unknown>
  const common = { label: str(d.label) ?? "", description: str(d.description) }
  let data: FlowNodeData
  switch (type) {
    case "start":
      data = { ...common, trigger: trigger.type, schedules: trigger.schedules.length ? trigger.schedules : undefined }
      break
    case "end":
      data = { ...common, output: jsonToText(d.output) }
      break
    case "set": {
      const values = d.values && typeof d.values === "object" ? (d.values as Record<string, unknown>) : {}
      data = { ...common, assignments: Object.entries(values).map(([key, v]) => ({ key, value: jsonToText(v) ?? "" })) }
      break
    }
    case "condition":
      data = {
        ...common,
        path: str(d.path) ?? "",
        op: (str(d.op) ?? "eq") as "eq",
        value: d.value === undefined || d.value === null ? "" : typeof d.value === "string" ? d.value : JSON.stringify(d.value),
        trueLabel: str(d.trueLabel) ?? "Sí",
        falseLabel: str(d.falseLabel) ?? "No",
      }
      break
    case "delay":
      data = { ...common, amount: numOr(d.amount, 60), unit: (str(d.unit) ?? "seconds") as "seconds" }
      break
    case "http_request": {
      const secret = new Set((Array.isArray(d.secretHeaders) ? d.secretHeaders : []).filter((x): x is string => typeof x === "string").map((x) => x.toLowerCase()))
      const headers = d.headers && typeof d.headers === "object" ? (d.headers as Record<string, unknown>) : {}
      data = {
        ...common,
        method: (str(d.method) ?? "GET") as "GET",
        url: str(d.url) ?? "",
        headers: Object.entries(headers).map(([name, v]) => {
          const value = typeof v === "string" ? v : ""
          return { name, value, secret: value === REDACTED || secret.has(name.toLowerCase()) }
        }),
        body: jsonToText(d.body),
        timeoutSecs: numOr(d.timeoutSecs, 30),
        retries: numOr(d.retries),
      }
      break
    }
    case "human_task":
      data = {
        ...common,
        instructions: str(d.instructions),
        confirmLabel: str(d.confirmLabel) ?? "Continuar",
        assigneeRole: str(d.assigneeRole) as "ADMIN" | undefined,
        assigneeUserId: str(d.assigneeUserId),
      }
      break
    case "note":
      data = { ...common, text: str(d.text) ?? "" }
      break
  }
  const pos = (raw.position ?? {}) as { x?: unknown; y?: unknown }
  return { id: String(raw.id), type, position: { x: toNumber(pos.x), y: toNumber(pos.y) }, data: dropEmpty(data) }
}

/** Definición del servidor (`FlowDetail` o una versión) → grafo del editor. */
export function fromServerGraph(def: { nodes?: unknown; edges?: unknown; triggers?: unknown }): FlowGraph {
  const triggers = Array.isArray(def.triggers) ? (def.triggers as { type?: unknown; config?: { expression?: unknown; timezone?: unknown } }[]) : []
  const schedules = triggers
    .filter((t) => t.type === "cron")
    .map((t) => ({ expression: str(t.config?.expression) ?? "", timezone: str(t.config?.timezone) ?? "UTC" }))
  const trigger: StartTrigger = {
    type: schedules.length ? "schedule" : triggers.some((t) => t.type === "webhook") ? "webhook" : "manual",
    schedules,
  }
  const nodes = (Array.isArray(def.nodes) ? def.nodes : [])
    .filter((n): n is Record<string, unknown> => !!n && typeof n === "object" && typeof (n as { id?: unknown }).id === "string")
    .map((n) => nodeFromServer(n, trigger))
  const ids = new Set(nodes.map((n) => n.id))
  const edges = (Array.isArray(def.edges) ? def.edges : [])
    .filter((e): e is Record<string, unknown> => !!e && typeof e === "object")
    .filter((e) => typeof e.source === "string" && typeof e.target === "string" && ids.has(e.source) && ids.has(e.target))
    .map((e, i) => {
      const out: FlowEdgeJson = { id: typeof e.id === "string" ? e.id : `e_${i}`, source: e.source as string, target: e.target as string }
      if (typeof e.sourceHandle === "string") out.sourceHandle = e.sourceHandle
      if (typeof e.label === "string" && e.label) out.label = e.label
      return out
    })
  return { nodes, edges }
}

function nodeToServer(n: FlowNodeJson): Record<string, unknown> {
  const d = n.data as Record<string, unknown>
  const common = { label: str(d.label) || undefined, description: str(d.description) || undefined }
  let data: Record<string, unknown>
  switch (n.type) {
    case "start":
      data = { ...common }
      break
    case "end":
      data = { ...common, output: textToJson(str(d.output)) }
      break
    case "set": {
      const values: Record<string, unknown> = {}
      for (const a of (Array.isArray(d.assignments) ? d.assignments : []) as { key: string; value: string }[]) {
        if (a.key.trim()) values[a.key.trim()] = textToJson(a.value) ?? ""
      }
      data = { ...common, values }
      break
    }
    case "condition":
      data = {
        ...common,
        path: str(d.path)?.trim(),
        op: str(d.op) ?? "eq",
        value: d.op === "exists" ? undefined : textToJson(str(d.value)),
        trueLabel: str(d.trueLabel) || undefined,
        falseLabel: str(d.falseLabel) || undefined,
      }
      break
    case "delay":
      data = { ...common, amount: numOr(d.amount, 60), unit: str(d.unit) ?? "seconds" }
      break
    case "http_request": {
      const headers: Record<string, string> = {}
      for (const h of (Array.isArray(d.headers) ? d.headers : []) as HeaderRow[]) {
        if (!h.name.trim()) continue
        // Un secreto sin reemplazar se reenvía como `REDACTED`: el servidor conserva el valor cifrado.
        headers[h.name.trim()] = h.secret ? REDACTED : h.value
      }
      data = {
        ...common,
        method: str(d.method) ?? "GET",
        url: str(d.url)?.trim(),
        headers: Object.keys(headers).length ? headers : undefined,
        body: textToJson(str(d.body)),
        timeoutSecs: numOr(d.timeoutSecs),
        retries: numOr(d.retries),
      }
      break
    }
    case "human_task":
      data = {
        ...common,
        instructions: str(d.instructions) || undefined,
        confirmLabel: str(d.confirmLabel) || undefined,
        assigneeRole: str(d.assigneeRole) || undefined,
        assigneeUserId: str(d.assigneeUserId) || undefined,
      }
      break
    case "note":
      data = { ...common, text: str(d.text) || undefined }
      break
  }
  for (const k of Object.keys(data)) if (data[k] === undefined) delete data[k]
  return { id: n.id, type: n.type, position: n.position, data }
}

/** Grafo del editor → cuerpo de `POST/PUT /api/flows` (`nodes`, `edges`, `triggers`). */
export function toServerGraph(g: FlowGraph): ServerFlowGraph {
  const types = new Map(g.nodes.map((n) => [n.id, n.type]))
  const start = g.nodes.find((n) => n.type === "start")
  const trig = str(start?.data.trigger) ?? "manual"
  const schedules = (Array.isArray(start?.data.schedules) ? start.data.schedules : []) as CronScheduleRow[]
  const triggers: Record<string, unknown>[] =
    trig === "schedule"
      ? schedules.map((s) => ({ type: "cron", config: { expression: s.expression.trim().replace(/\s+/g, " "), timezone: s.timezone || "UTC" } }))
      : [{ type: trig === "webhook" ? "webhook" : "manual" }]
  return {
    nodes: g.nodes.map(nodeToServer),
    edges: g.edges.map((e) => {
      const out: Record<string, unknown> = { id: e.id, source: e.source, target: e.target }
      if (types.get(e.source) === "condition" && e.sourceHandle) out.sourceHandle = e.sourceHandle
      if (e.label) out.label = e.label
      return out
    }),
    triggers,
  }
}
