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

export const nodeDataSchemas = {
  start: z.object({
    ...base,
    trigger: z._default(z.enum(["manual", "webhook", "schedule"]), "manual"),
    cron: z.optional(text(120)),
  }),
  end: z.object({ ...base, output: jsonText }),
  set: z.object({
    ...base,
    assignments: z._default(
      z.array(z.object({ key: required(120, "Falta el nombre"), value: text(5000) })).check(z.maxLength(100)),
      [],
    ),
  }),
  condition: z.object({
    ...base,
    expression: required(2000, "Falta la expresión"),
    trueLabel: z._default(text(40), "Sí"),
    falseLabel: z._default(text(40), "No"),
  }),
  delay: z.object({
    ...base,
    amount: z._default(int(0, 1_000_000), 60),
    unit: z._default(z.enum(["seconds", "minutes", "hours", "days"]), "seconds"),
  }),
  http_request: z.object({
    ...base,
    method: z._default(z.enum(["GET", "POST", "PUT", "PATCH", "DELETE"]), "GET"),
    url: required(2000, "Falta la URL").check(
      z.refine((u) => /^https?:\/\//i.test(u) || u.includes("{{"), { error: "Debe empezar por http:// o https://" }),
    ),
    headers: jsonText,
    body: z.optional(text(100_000)),
    timeoutSeconds: z._default(int(1, 600), 30),
  }),
  human_task: z.object({
    ...base,
    assignee: z.optional(text(200)),
    instructions: z.optional(text(10_000)),
    confirmLabel: z._default(text(40), "Continuar"),
    dueInHours: z.optional(int(0, 24 * 365)),
  }),
  note: z.object({ ...base, text: z._default(text(10_000), "") }),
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
      return { label: NODE_LABELS.set, assignments: [] }
    case "condition":
      return { label: NODE_LABELS.condition, expression: "", trueLabel: "Sí", falseLabel: "No" }
    case "delay":
      return { label: NODE_LABELS.delay, amount: 60, unit: "seconds" }
    case "http_request":
      return { label: NODE_LABELS.http_request, method: "GET", url: "", timeoutSeconds: 30 }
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

/** Lee un JSON guardado (posiblemente de la v0.1 o incompleto) y lo normaliza. */
export function parseFlowJson(raw: unknown): FlowGraph {
  const obj = (raw && typeof raw === "object" ? raw : {}) as { nodes?: unknown; edges?: unknown }
  const nodes = Array.isArray(obj.nodes) ? obj.nodes : []
  const edges = Array.isArray(obj.edges) ? obj.edges : []
  const legacy: Record<string, FlowNodeType> = { http: "http_request", manual: "human_task", notification: "http_request" }
  const goodNodes: LooseNode[] = nodes
    .filter((n): n is LooseNode => !!n && typeof n === "object" && typeof (n as LooseNode).id === "string")
    .map((n) => ({
      id: n.id,
      type: isFlowNodeType(n.type) ? n.type : (legacy[n.type ?? ""] ?? "note"),
      position: {
        x: toNumber((n.position as { x?: unknown } | undefined)?.x),
        y: toNumber((n.position as { y?: unknown } | undefined)?.y),
      },
      data: n.data && typeof n.data === "object" ? n.data : {},
    }))
  const goodEdges = edges.filter(
    (e): e is LooseEdge =>
      !!e && typeof e === "object" && typeof (e as LooseEdge).source === "string" && typeof (e as LooseEdge).target === "string",
  )
  return toFlowJson(
    goodNodes,
    goodEdges.map((e, i) => ({ ...e, id: typeof e.id === "string" ? e.id : `e_${i}` })),
  )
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
  if (!graph.nodes.some((n) => n.type === "end")) issues.push({ level: "warning", message: "El flujo no tiene nodo de fin" })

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
      issues.push({ level: "warning", message: `${name}: no tiene entradas`, nodeId: n.id })
    if (n.type !== "end" && !(outgoing.get(n.id)?.length))
      issues.push({ level: "warning", message: `${name}: no tiene salidas`, nodeId: n.id })
  }
  return issues
}

export function newNodeId(type: FlowNodeType): string {
  return `${type}_${crypto.randomUUID().slice(0, 8)}`
}
