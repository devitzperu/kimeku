import type { UseQueryResult } from "@tanstack/react-query"
import { AlertTriangle, RotateCcw } from "lucide-react"
import { errorMessage } from "@/api/query"
import { EmptyState } from "@/components/layout/empty-state"
import { Button } from "@/components/ui/button"
import { Skeleton } from "@/components/ui/skeleton"

/** Filas fantasma mientras carga. */
export function LoadingRows({ rows = 4, label = "Cargando" }: { rows?: number; label?: string }) {
  return (
    <div className="space-y-2" aria-busy="true" aria-label={label}>
      {Array.from({ length: rows }, (_, i) => (
        <Skeleton key={i} className="h-12 w-full" />
      ))}
    </div>
  )
}

export function ErrorPanel({ error, onRetry }: { error: unknown; onRetry?: () => void }) {
  return (
    <div role="alert" className="flex flex-col items-center gap-3 rounded-lg border border-danger/30 bg-danger-subtle px-6 py-10 text-center">
      <AlertTriangle className="h-5 w-5 text-danger" aria-hidden />
      <p className="text-sm text-danger">{errorMessage(error)}</p>
      {onRetry && (
        <Button variant="outline" size="sm" onClick={onRetry}>
          <RotateCcw aria-hidden />
          Reintentar
        </Button>
      )}
    </div>
  )
}

/**
 * Renderiza carga / error / vacío / datos de una consulta.
 * `isEmpty` decide cuándo mostrar `empty`.
 */
export function QueryState<T>({
  query,
  isEmpty,
  empty,
  children,
  rows,
}: {
  query: Pick<UseQueryResult<T>, "data" | "error" | "isPending" | "refetch">
  isEmpty?: (data: T) => boolean
  empty?: { icon?: React.ReactNode; title: string; description?: string; action?: React.ReactNode }
  children: (data: T) => React.ReactNode
  rows?: number
}) {
  if (query.isPending) return <LoadingRows rows={rows} />
  if (query.error && query.data === undefined) return <ErrorPanel error={query.error} onRetry={() => void query.refetch()} />
  const data = query.data as T
  if (empty && isEmpty?.(data)) return <EmptyState {...empty} />
  return <>{children(data)}</>
}
