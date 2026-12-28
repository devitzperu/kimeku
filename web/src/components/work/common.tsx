/** Piezas comunes de las páginas de trabajo: estados de carga/error, enlaces de vuelta, fechas, confirmaciones. */
import * as React from "react"
import { Link, type LinkProps } from "@tanstack/react-router"
import { format, formatDistanceToNow } from "date-fns"
import { es } from "date-fns/locale"
import { AlertTriangle, ArrowLeft, Loader2, RefreshCw } from "lucide-react"
import { ApiError } from "@/api/client"
import { errorMessage } from "@/api/query"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Skeleton } from "@/components/ui/skeleton"
import { cn } from "@/lib/utils"

export function fmtDate(d: string | null | undefined, pattern = "d MMM yyyy, HH:mm"): string {
  if (!d) return "—"
  const date = new Date(d)
  return Number.isNaN(date.getTime()) ? "—" : format(date, pattern, { locale: es })
}

export function fromNow(d: string | null | undefined): string {
  if (!d) return "—"
  const date = new Date(d)
  return Number.isNaN(date.getTime()) ? "—" : formatDistanceToNow(date, { addSuffix: true, locale: es })
}

export function BackLink({ to, params, label }: { to: NonNullable<LinkProps["to"]>; params?: LinkProps["params"]; label: string }) {
  return (
    <Button asChild variant="ghost" size="sm" className="-ml-3">
      <Link to={to} params={params}>
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden />
        <span className="font-mono text-[11px] uppercase tracking-wider">{label}</span>
      </Link>
    </Button>
  )
}

export function LoadingBlock({ rows = 4, label = "Cargando" }: { rows?: number; label?: string }) {
  return (
    <div className="space-y-2" aria-busy="true" aria-label={label}>
      {Array.from({ length: rows }, (_, i) => (
        <Skeleton key={i} className={cn("h-9", i % 2 ? "w-4/5" : "w-full")} />
      ))}
    </div>
  )
}

export function ErrorBlock({ error, onRetry, className }: { error: unknown; onRetry?: () => void; className?: string }) {
  const notFound = error instanceof ApiError && error.status === 404
  return (
    <div role="alert" className={cn("flex flex-col items-center gap-3 rounded-lg border border-danger/30 bg-danger-subtle px-6 py-10 text-center", className)}>
      <AlertTriangle className="h-5 w-5 text-danger" aria-hidden />
      <p className="text-sm text-danger">{notFound ? "No existe o no tienes acceso." : errorMessage(error)}</p>
      {onRetry && !notFound && (
        <Button variant="outline" size="sm" onClick={onRetry}>
          <RefreshCw className="h-3.5 w-3.5" aria-hidden />
          Reintentar
        </Button>
      )}
    </div>
  )
}

export function InlineSpinner({ label }: { label?: string }) {
  return (
    <span className="inline-flex items-center gap-2 text-xs text-fg-muted" aria-live="polite">
      <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />
      {label}
    </span>
  )
}

const STATUS: Record<string, { label: string; variant: "default" | "accent" | "success" | "warning" | "danger" | "info" | "outline" }> = {
  PENDING: { label: "Pendiente", variant: "default" },
  IN_PROGRESS: { label: "En curso", variant: "info" },
  RUNNING: { label: "Ejecutando", variant: "info" },
  WAITING_INPUT: { label: "Esperando a una persona", variant: "warning" },
  COMPLETED: { label: "Completado", variant: "success" },
  SKIPPED: { label: "Omitido", variant: "outline" },
  FAILED: { label: "Falló", variant: "danger" },
  CANCELLED: { label: "Cancelado", variant: "danger" },
}

export function statusLabel(status: string): string {
  return STATUS[status]?.label ?? status
}

export function StatusBadge({ status, className }: { status: string; className?: string }) {
  const s = STATUS[status] ?? { label: status, variant: "outline" as const }
  return (
    <Badge variant={s.variant} className={className} data-status={status}>
      {s.label}
    </Badge>
  )
}

/** Diálogo de confirmación controlado. */
export function ConfirmDialog({
  open,
  onOpenChange,
  title,
  description,
  confirmLabel = "Confirmar",
  destructive = false,
  pending = false,
  onConfirm,
  children,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: string
  description?: React.ReactNode
  confirmLabel?: string
  destructive?: boolean
  pending?: boolean
  onConfirm: () => void
  children?: React.ReactNode
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{title}</DialogTitle>
          {description && <DialogDescription>{description}</DialogDescription>}
        </DialogHeader>
        {children}
        <DialogFooter>
          <Button variant="outline" onClick={() => onOpenChange(false)} disabled={pending}>
            Cancelar
          </Button>
          <Button variant={destructive ? "destructive" : "default"} onClick={onConfirm} disabled={pending}>
            {pending && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
            {confirmLabel}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}

/** Sección con título pequeño (estilo de la app). */
export function Section({ title, actions, children, className }: { title: string; actions?: React.ReactNode; children: React.ReactNode; className?: string }) {
  return (
    <section className={cn("space-y-3", className)} aria-label={title}>
      <div className="flex items-center justify-between gap-2">
        <h2 className="font-mono text-[10px] uppercase tracking-widest text-fg-subtle">{title}</h2>
        {actions}
      </div>
      {children}
    </section>
  )
}

/** Mensaje de "sin elementos" compacto para listas dentro de una página. */
export function EmptyLine({ children }: { children: React.ReactNode }) {
  return <p className="rounded-md border border-dashed border-border px-3 py-4 text-center text-sm text-fg-muted">{children}</p>
}

/** Muestra un JSON con formato (solo lectura). */
export function JsonBlock({ value, className }: { value: unknown; className?: string }) {
  if (value === undefined || value === null) return <p className="text-xs text-fg-subtle italic">—</p>
  return (
    <pre className={cn("max-h-80 overflow-auto rounded-md border border-border bg-muted/40 p-3 font-mono text-[11px] leading-relaxed", className)}>
      {JSON.stringify(value, null, 2)}
    </pre>
  )
}
