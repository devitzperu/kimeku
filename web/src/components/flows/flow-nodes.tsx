import { Handle, type Node, type NodeProps, Position } from "@xyflow/react"
import { Clock, Flag, Globe, GitFork, type LucideIcon, Play, StickyNote, UserCheck, Variable } from "lucide-react"
import { cn } from "@/lib/utils"
import { type FlowNodeData, type FlowNodeType, handlesFor, NODE_LABELS, NODE_TYPES } from "./flow-model"

export type FlowNode = Node<FlowNodeData, FlowNodeType>

export const NODE_META: Record<FlowNodeType, { label: string; icon: LucideIcon; color: string; hint: string }> = {
  start: { label: NODE_LABELS.start, icon: Play, color: "var(--success)", hint: "Punto de entrada" },
  end: { label: NODE_LABELS.end, icon: Flag, color: "var(--danger)", hint: "Termina el flujo" },
  set: { label: NODE_LABELS.set, icon: Variable, color: "var(--accent)", hint: "Define variables" },
  condition: { label: NODE_LABELS.condition, icon: GitFork, color: "var(--warning)", hint: "Divide en Sí / No" },
  delay: { label: NODE_LABELS.delay, icon: Clock, color: "var(--info)", hint: "Espera un tiempo" },
  http_request: { label: NODE_LABELS.http_request, icon: Globe, color: "var(--accent)", hint: "Llama a una API" },
  human_task: { label: NODE_LABELS.human_task, icon: UserCheck, color: "var(--info)", hint: "Espera a una persona" },
  note: { label: NODE_LABELS.note, icon: StickyNote, color: "var(--warning)", hint: "Comentario en el lienzo" },
}

const UNIT_SHORT: Record<string, string> = { seconds: "s", minutes: "min", hours: "h", days: "d" }

const OP_SHORT: Record<string, string> = { eq: "=", ne: "≠", gt: ">", lt: "<", contains: "contiene", exists: "existe" }

const s = (v: unknown) => (typeof v === "string" ? v : "")

export function subtitleFor(type: FlowNodeType, d: FlowNodeData): string | null {
  switch (type) {
    case "start":
      if (d.trigger === "schedule") {
        const rows = Array.isArray(d.schedules) ? (d.schedules as { expression?: unknown }[]) : []
        const first = s(rows[0]?.expression)
        return `programado ${first}${rows.length > 1 ? ` (+${rows.length - 1})` : ""}`.trim()
      }
      return d.trigger === "webhook" ? "webhook" : "manual"
    case "http_request":
      return s(d.url) ? `${s(d.method) || "GET"} ${s(d.url).slice(0, 32)}` : null
    case "delay":
      return typeof d.amount === "number" ? `${d.amount} ${UNIT_SHORT[s(d.unit)] ?? "s"}` : null
    case "condition":
      return s(d.path) ? `${s(d.path)} ${OP_SHORT[s(d.op)] ?? "="} ${d.op === "exists" ? "" : s(d.value)}`.trim().slice(0, 32) : null
    case "set":
      return Array.isArray(d.assignments) && d.assignments.length ? `${d.assignments.length} variable(s)` : null
    case "human_task":
      return s(d.assigneeRole) ? `rol ${s(d.assigneeRole)}` : s(d.assigneeUserId) ? "persona asignada" : null
    default:
      return null
  }
}

const handleClass = "!h-2.5 !w-2.5 !border-2 !border-elevated !bg-fg-subtle"

function FlowNodeView({ data, type, selected }: NodeProps<FlowNode>) {
  const meta = NODE_META[type]
  const Icon = meta.icon
  const handles = handlesFor(type)

  if (type === "note") {
    return (
      <div
        className={cn(
          "max-w-[240px] min-w-[160px] rounded-md border px-3 py-2 text-xs shadow-sm",
          "border-warning/40 bg-warning-subtle text-fg",
          selected && "ring-2 ring-accent/40",
        )}
      >
        <p className="font-medium">{data.label || meta.label}</p>
        {typeof data.text === "string" && data.text && <p className="mt-1 whitespace-pre-wrap text-fg-muted">{data.text}</p>}
      </div>
    )
  }

  const subtitle = subtitleFor(type, data)
  return (
    <div
      className={cn(
        "relative min-w-[180px] max-w-[260px] rounded-lg border bg-elevated px-3 py-2 shadow-sm transition-shadow",
        selected ? "border-accent ring-2 ring-accent/30" : "border-border",
      )}
    >
      {handles.target && <Handle type="target" position={Position.Left} className={handleClass} />}
      <div className="flex items-center gap-2">
        <div
          className="flex h-7 w-7 shrink-0 items-center justify-center rounded-md"
          style={{ background: `color-mix(in oklch, ${meta.color} 18%, transparent)`, color: meta.color }}
          aria-hidden
        >
          <Icon className="h-3.5 w-3.5" />
        </div>
        <div className="min-w-0 flex-1">
          <p className="truncate text-xs font-medium">{data.label || meta.label}</p>
          <p className="truncate font-mono text-[9px] uppercase tracking-wider text-fg-subtle">{subtitle ?? meta.label}</p>
        </div>
      </div>
      {type === "condition" ? (
        <>
          <Handle type="source" id="true" position={Position.Right} style={{ top: "35%" }} className={cn(handleClass, "!bg-success")} />
          <Handle type="source" id="false" position={Position.Right} style={{ top: "70%" }} className={cn(handleClass, "!bg-danger")} />
          <span className="pointer-events-none absolute -right-7 top-[22%] font-mono text-[9px] text-success">
            {s(data.trueLabel) || "Sí"}
          </span>
          <span className="pointer-events-none absolute -right-7 top-[58%] font-mono text-[9px] text-danger">
            {s(data.falseLabel) || "No"}
          </span>
        </>
      ) : (
        handles.sources.map((id) => <Handle key={id} type="source" id={id} position={Position.Right} className={handleClass} />)
      )}
    </div>
  )
}

export const nodeTypes = Object.fromEntries(NODE_TYPES.map((t) => [t, FlowNodeView]))
