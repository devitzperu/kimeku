import * as React from "react"
import { ChevronsUpDown, Minus, Plus } from "lucide-react"
import { Badge } from "@/components/ui/badge"
import {
  type DiffHunk,
  diffFields,
  diffLines,
  diffStats,
  type FieldChange,
  formatValue,
  isMultiline,
  type LineOp,
  toHunks,
} from "@/lib/diff"
import { cn } from "@/lib/utils"

// ── Diff de líneas ─────────────────────────────────────────────────────

export interface LineDiffProps {
  before: string
  after: string
  /** Líneas de contexto alrededor de cada cambio. */
  context?: number
  className?: string
  /** Etiqueta accesible (p. ej. "Descripción"). */
  label?: string
}

/** Diff de líneas en formato unificado, con las zonas sin cambios plegadas. */
export function LineDiff({ before, after, context = 3, className, label }: LineDiffProps) {
  const ops = React.useMemo(() => diffLines(before, after), [before, after])
  const hunks = React.useMemo(() => toHunks(ops, context), [ops, context])
  const stats = diffStats(ops)

  if (stats.added === 0 && stats.removed === 0) {
    return <p className="text-xs text-fg-subtle italic">Sin cambios</p>
  }

  return (
    <div className={cn("overflow-hidden rounded-md border border-border bg-elevated", className)}>
      <div className="flex items-center gap-3 border-b border-border bg-muted/60 px-3 py-1.5 font-mono text-[10px] uppercase tracking-wider">
        {label && <span className="text-fg-muted">{label}</span>}
        <span className="text-success" aria-label={`${stats.added} líneas añadidas`}>
          +{stats.added}
        </span>
        <span className="text-danger" aria-label={`${stats.removed} líneas eliminadas`}>
          −{stats.removed}
        </span>
      </div>
      <div className="overflow-x-auto">
        <table className="w-full border-collapse font-mono text-xs" aria-label={label ? `Cambios en ${label}` : "Cambios"}>
          <tbody>
            {hunks.map((h, i) => (
              <Hunk key={i} hunk={h} />
            ))}
          </tbody>
        </table>
      </div>
    </div>
  )
}

function Hunk({ hunk }: { hunk: DiffHunk }) {
  const [expanded, setExpanded] = React.useState(false)
  if (hunk.kind === "collapsed" && !expanded) {
    return (
      <tr>
        <td colSpan={4} className="bg-muted/40 p-0">
          <button
            type="button"
            onClick={() => setExpanded(true)}
            className="flex w-full items-center justify-center gap-2 px-3 py-1 text-[11px] text-fg-muted hover:bg-subtle hover:text-fg"
          >
            <ChevronsUpDown className="h-3 w-3" aria-hidden />
            {hunk.ops.length} líneas sin cambios
          </button>
        </td>
      </tr>
    )
  }
  return (
    <>
      {hunk.ops.map((op, i) => (
        <DiffRow key={i} op={op} />
      ))}
    </>
  )
}

function DiffRow({ op }: { op: LineOp }) {
  const oldNo = op.type === "add" ? "" : op.oldNo
  const newNo = op.type === "del" ? "" : op.newNo
  return (
    <tr
      data-op={op.type}
      className={cn(op.type === "add" && "bg-success-subtle", op.type === "del" && "bg-danger-subtle")}
    >
      <td className="w-10 select-none border-r border-border px-2 text-right text-fg-subtle align-top">{oldNo}</td>
      <td className="w-10 select-none border-r border-border px-2 text-right text-fg-subtle align-top">{newNo}</td>
      <td
        className={cn(
          "w-5 select-none px-1 text-center align-top",
          op.type === "add" && "text-success",
          op.type === "del" && "text-danger",
        )}
      >
        {op.type === "add" ? (
          <>
            <span aria-hidden>+</span>
            <span className="sr-only">añadida</span>
          </>
        ) : op.type === "del" ? (
          <>
            <span aria-hidden>−</span>
            <span className="sr-only">eliminada</span>
          </>
        ) : null}
      </td>
      <td className="whitespace-pre-wrap break-words px-2 py-px text-fg">{op.text || " "}</td>
    </tr>
  )
}

const asString = (v: unknown) => (typeof v === "string" ? v : v === undefined || v === null ? "" : formatValue(v))

// ── Diff de campos ─────────────────────────────────────────────────────

export interface DiffViewerProps {
  before: Record<string, unknown> | null | undefined
  after: Record<string, unknown> | null | undefined
  /** Nombre visible de cada campo (p. ej. `{ title: "Título" }`). */
  labels?: Record<string, string>
  /** Campos que se ignoran (p. ej. `updatedAt`). */
  ignore?: string[]
  /** Orden preferido de los campos. */
  order?: string[]
  /** Campos que siempre se muestran como diff de líneas. */
  textFields?: string[]
  /** Formato propio para un campo (p. ej. ids → nombres). */
  formatField?: (field: string, value: unknown) => React.ReactNode
  className?: string
  emptyText?: string
}

const KIND_LABEL: Record<FieldChange["kind"], { text: string; variant: "success" | "danger" | "info" }> = {
  added: { text: "añadido", variant: "success" },
  removed: { text: "eliminado", variant: "danger" },
  changed: { text: "modificado", variant: "info" },
}

/** Visor de cambios entre dos versiones: cambios de campos + diff de líneas para textos largos. */
export function DiffViewer({
  before,
  after,
  labels = {},
  ignore,
  order,
  textFields = [],
  formatField,
  className,
  emptyText = "No hay diferencias entre estas versiones",
}: DiffViewerProps) {
  const changes = React.useMemo(() => diffFields(before, after, { ignore, order }), [before, after, ignore, order])

  if (changes.length === 0) return <p className={cn("text-sm text-fg-subtle italic", className)}>{emptyText}</p>

  return (
    <ul className={cn("space-y-3", className)} aria-label="Cambios por campo">
      {changes.map((c) => {
        const label = labels[c.field] ?? c.field
        const kind = KIND_LABEL[c.kind]
        const asText =
          textFields.includes(c.field) ||
          (typeof (c.before ?? "") === "string" && typeof (c.after ?? "") === "string" && (isMultiline(c.before) || isMultiline(c.after)))
        return (
          <li key={c.field} className="space-y-1.5" data-field={c.field}>
            <div className="flex items-center gap-2">
              <span className="text-sm font-medium">{label}</span>
              <Badge variant={kind.variant}>{kind.text}</Badge>
            </div>
            {asText ? (
              <LineDiff before={asString(c.before)} after={asString(c.after)} label={label} />
            ) : (
              <div className="grid gap-1.5 sm:grid-cols-2">
                <ValueBox tone="before" value={c.before} render={formatField ? (v) => formatField(c.field, v) : undefined} />
                <ValueBox tone="after" value={c.after} render={formatField ? (v) => formatField(c.field, v) : undefined} />
              </div>
            )}
          </li>
        )
      })}
    </ul>
  )
}

function ValueBox({
  tone,
  value,
  render,
}: {
  tone: "before" | "after"
  value: unknown
  render?: (v: unknown) => React.ReactNode
}) {
  const Icon = tone === "before" ? Minus : Plus
  return (
    <div
      className={cn(
        "flex items-start gap-2 rounded-md border px-3 py-2 text-xs",
        tone === "before" ? "border-danger/30 bg-danger-subtle/60" : "border-success/30 bg-success-subtle/60",
      )}
    >
      <Icon className={cn("mt-0.5 h-3 w-3 shrink-0", tone === "before" ? "text-danger" : "text-success")} aria-hidden />
      <span className="sr-only">{tone === "before" ? "Antes:" : "Después:"}</span>
      <div className="min-w-0 whitespace-pre-wrap break-words font-mono text-fg">
        {render ? render(value) : formatValue(value)}
      </div>
    </div>
  )
}
