import * as React from "react"
import { format, isSameDay } from "date-fns"
import { es } from "date-fns/locale"
import {
  ArrowRightLeft,
  ChevronDown,
  CirclePlus,
  History,
  ListOrdered,
  Loader2,
  type LucideIcon,
  Pencil,
  RotateCcw,
  Trash2,
  Zap,
} from "lucide-react"
import { DiffViewer, type DiffViewerProps } from "@/components/versions/diff-viewer"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

/** Evento de la línea de tiempo (tabla `activity_log`). */
export type ActivityItem = {
  id: string
  /** `created`, `updated`, `deleted`, `moved`, `reordered`, `restored`, `status_changed`… */
  action: string
  actor: { id?: string; name: string } | null
  createdAt: string | Date
  entityType?: string
  entityTitle?: string | null
  /** Motivo o nota del cambio. */
  reason?: string | null
  before?: Record<string, unknown> | null
  after?: Record<string, unknown> | null
}

type ActionMeta = { label: string; icon: LucideIcon; tone: string }

export const ACTION_META: Record<string, ActionMeta> = {
  created: { label: "Creó", icon: CirclePlus, tone: "text-success" },
  updated: { label: "Modificó", icon: Pencil, tone: "text-info" },
  deleted: { label: "Eliminó", icon: Trash2, tone: "text-danger" },
  moved: { label: "Movió", icon: ArrowRightLeft, tone: "text-warning" },
  reordered: { label: "Reordenó", icon: ListOrdered, tone: "text-warning" },
  restored: { label: "Restauró", icon: RotateCcw, tone: "text-accent" },
  status_changed: { label: "Cambió el estado de", icon: Zap, tone: "text-info" },
}

const FALLBACK: ActionMeta = { label: "Actualizó", icon: History, tone: "text-fg-muted" }

export function actionMeta(action: string): ActionMeta {
  return ACTION_META[action] ?? { ...FALLBACK, label: action.replace(/_/g, " ") }
}

const ENTITY_LABEL: Record<string, string> = {
  process: "proceso",
  flow: "flujo",
  bitacora: "bitácora",
  historial: "ejecución",
  todo: "actividad",
  file: "archivo",
  user: "usuario",
  area: "área",
  client: "cliente",
  tag: "etiqueta",
}

const toDate = (d: string | Date) => (typeof d === "string" ? new Date(d) : d)

export interface ActivityTimelineProps {
  items: ActivityItem[]
  loading?: boolean
  error?: string | null
  hasMore?: boolean
  onLoadMore?: () => void
  loadingMore?: boolean
  emptyText?: string
  /** Opciones del visor de diferencias (nombres de campos, campos ignorados…). */
  diff?: Pick<DiffViewerProps, "labels" | "ignore" | "order" | "textFields" | "formatField">
  /** Mostrar el tipo y título de la entidad (útil en una línea de tiempo global). */
  showEntity?: boolean
  className?: string
}

/** Línea de tiempo de actividad agrupada por día, con el diff antes/después de cada cambio. */
export function ActivityTimeline({
  items,
  loading = false,
  error,
  hasMore = false,
  onLoadMore,
  loadingMore = false,
  emptyText = "Sin actividad registrada",
  diff,
  showEntity = false,
  className,
}: ActivityTimelineProps) {
  if (loading) {
    return (
      <div className="flex items-center justify-center py-10 text-fg-muted" aria-busy="true">
        <Loader2 className="h-4 w-4 animate-spin" aria-hidden />
        <span className="sr-only">Cargando actividad</span>
      </div>
    )
  }
  if (error) {
    return (
      <p role="alert" className="rounded-md border border-danger/30 bg-danger-subtle px-3 py-2 text-xs text-danger">
        {error}
      </p>
    )
  }
  if (items.length === 0) {
    return (
      <div className="flex flex-col items-center gap-2 rounded-md border border-dashed border-border py-10 text-center">
        <History className="h-5 w-5 text-fg-subtle" aria-hidden />
        <p className="text-sm text-fg-muted">{emptyText}</p>
        <p className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">Los cambios futuros quedarán aquí</p>
      </div>
    )
  }

  const groups: { day: Date; items: ActivityItem[] }[] = []
  for (const it of items) {
    const d = toDate(it.createdAt)
    const last = groups[groups.length - 1]
    if (last && isSameDay(last.day, d)) last.items.push(it)
    else groups.push({ day: d, items: [it] })
  }

  return (
    <div className={cn("space-y-6", className)}>
      {groups.map((g) => (
        <section key={g.day.toISOString()} aria-label={format(g.day, "PPPP", { locale: es })}>
          <h3 className="mb-3 font-mono text-[10px] uppercase tracking-widest text-fg-subtle">
            {format(g.day, "EEEE d 'de' MMMM yyyy", { locale: es })}
          </h3>
          <ol className="relative space-y-3 border-l border-border pl-6">
            {g.items.map((it) => (
              <TimelineEntry key={it.id} item={it} diff={diff} showEntity={showEntity} />
            ))}
          </ol>
        </section>
      ))}
      {hasMore && onLoadMore && (
        <div className="flex justify-center">
          <Button variant="outline" size="sm" onClick={onLoadMore} disabled={loadingMore}>
            {loadingMore && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
            Cargar más
          </Button>
        </div>
      )}
    </div>
  )
}

function TimelineEntry({
  item,
  diff,
  showEntity,
}: {
  item: ActivityItem
  diff?: ActivityTimelineProps["diff"]
  showEntity: boolean
}) {
  const [open, setOpen] = React.useState(false)
  const meta = actionMeta(item.action)
  const Icon = meta.icon
  const date = toDate(item.createdAt)
  const hasDiff = Boolean(item.before || item.after)
  const panelId = React.useId()
  const entity = item.entityType ? (ENTITY_LABEL[item.entityType] ?? item.entityType) : null

  return (
    <li className="relative" data-action={item.action}>
      <span
        className="absolute -left-[35px] top-0.5 inline-flex h-6 w-6 items-center justify-center rounded-full border border-border bg-elevated"
        aria-hidden
      >
        <Icon className={cn("h-3.5 w-3.5", meta.tone)} />
      </span>
      <div className="space-y-1.5 rounded-md border border-border bg-elevated px-3 py-2">
        <div className="flex flex-wrap items-baseline justify-between gap-2">
          <p className="text-sm">
            <span className="font-medium">{item.actor?.name ?? "Sistema"}</span>{" "}
            <span className={meta.tone}>{meta.label.toLowerCase()}</span>
            {showEntity && entity && (
              <>
                {" "}
                <span className="text-fg-muted">{entity}</span>
                {item.entityTitle && <span className="font-medium"> «{item.entityTitle}»</span>}
              </>
            )}
          </p>
          <time dateTime={date.toISOString()} className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
            {format(date, "HH:mm", { locale: es })}
          </time>
        </div>
        {item.reason && (
          <p className="rounded-sm border-l-2 border-border-strong bg-muted/40 px-2 py-1.5 text-xs text-fg">{item.reason}</p>
        )}
        {hasDiff && (
          <>
            <Button
              type="button"
              variant="ghost"
              size="sm"
              className="-ml-2 h-7 text-xs"
              aria-expanded={open}
              aria-controls={panelId}
              onClick={() => setOpen((o) => !o)}
            >
              <ChevronDown className={cn("h-3.5 w-3.5 transition-transform", open && "rotate-180")} aria-hidden />
              {open ? "Ocultar cambios" : "Ver cambios"}
            </Button>
            {open && (
              <div id={panelId} className="pt-1">
                <DiffViewer before={item.before} after={item.after} {...diff} />
              </div>
            )}
          </>
        )}
      </div>
    </li>
  )
}
