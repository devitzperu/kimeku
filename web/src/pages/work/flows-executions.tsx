/**
 * Ejecuciones de todos los flujos visibles (`GET /api/flow-executions`), con filtros por
 * estado, flujo y proceso. Se refresca sola mientras haya ejecuciones en curso.
 */
import { Link, useNavigate, useSearch } from "@tanstack/react-router"
import { Activity, Loader2, RefreshCw } from "lucide-react"
import { ACTIVE_EXEC, type ExecutionFilters, useAllExecutions, useFlowList } from "@/api/flows"
import { EXECUTION_STATUSES, TRIGGER_LABEL } from "@/components/flows/flow-executions"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { BackLink, ErrorBlock, fmtDate, LoadingBlock, StatusBadge } from "@/components/work/common"
import { ProcessPicker } from "@/components/work/process-picker"
import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"

const ALL = "__all__"

export function FlowsExecutionsPage() {
  const search = useSearch({ from: "/_app/flows/ejecuciones" })
  const navigate = useNavigate({ from: "/flows/ejecuciones" })
  return <FlowsExecutionsView filters={search} onFilters={(f) => void navigate({ search: f, replace: true })} />
}

/** Vista sin dependencias del router de la página (se prueba aislada). */
export function FlowsExecutionsView({ filters, onFilters }: { filters: ExecutionFilters; onFilters: (f: ExecutionFilters) => void }) {
  const list = useAllExecutions(filters)
  const flows = useFlowList(filters.processId)
  const flowOptions = flows.data?.pages.flatMap((p) => p.items) ?? []
  const items = list.data?.pages.flatMap((p) => p.items) ?? []
  const live = items.some((e) => ACTIVE_EXEC.has(e.status))
  const set = (patch: Partial<ExecutionFilters>) => onFilters({ ...filters, ...patch })

  return (
    <div className="space-y-8 animate-fade-in">
      <BackLink to="/flows" label="Flujos" />
      <PageHeader
        ribbon="05 · Automatización"
        title="Ejecuciones"
        description="Ejecuciones de todos los flujos que puedes ver, de la más reciente a la más antigua."
        actions={
          <Button variant="outline" size="sm" onClick={() => void list.refetch()} disabled={list.isFetching}>
            <RefreshCw className={list.isFetching ? "h-3.5 w-3.5 animate-spin" : "h-3.5 w-3.5"} aria-hidden />
            Actualizar
          </Button>
        }
      />

      <div className="grid gap-3 sm:grid-cols-3">
        <Select value={filters.status ?? ALL} onValueChange={(v) => set({ status: v === ALL ? undefined : v })}>
          <SelectTrigger aria-label="Filtrar por estado">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>Todos los estados</SelectItem>
            {EXECUTION_STATUSES.map((s) => (
              <SelectItem key={s.value} value={s.value}>
                {s.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <ProcessPicker
          value={filters.processId ?? null}
          onChange={(id) => set({ processId: id ?? undefined, flowId: undefined })}
          allowNone
          noneLabel="Todos los procesos"
          ariaLabel="Filtrar por proceso"
        />
        <Select value={filters.flowId ?? ALL} onValueChange={(v) => set({ flowId: v === ALL ? undefined : v })}>
          <SelectTrigger aria-label="Filtrar por flujo">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>Todos los flujos</SelectItem>
            {flowOptions.map((f) => (
              <SelectItem key={f.id} value={f.id}>
                {f.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </div>

      {live && (
        <output className="inline-flex items-center gap-2 text-xs text-fg-muted">
          <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-accent" aria-hidden />
          Hay ejecuciones en curso: la lista se actualiza sola.
        </output>
      )}

      {list.isPending ? (
        <LoadingBlock rows={6} label="Cargando ejecuciones" />
      ) : list.isError ? (
        <ErrorBlock error={list.error} onRetry={() => void list.refetch()} />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<Activity className="h-5 w-5" />}
          title="Sin ejecuciones"
          description={filters.status || filters.flowId || filters.processId ? "Ninguna ejecución coincide con los filtros." : "Cuando un flujo se ejecute aparecerá aquí."}
        />
      ) : (
        <div className="space-y-3">
          <div className="overflow-x-auto rounded-lg border border-border bg-elevated">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Inicio</TableHead>
                  <TableHead>Flujo</TableHead>
                  <TableHead>Proceso</TableHead>
                  <TableHead>Estado</TableHead>
                  <TableHead>Disparador</TableHead>
                  <TableHead>Fin</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((e) => (
                  <TableRow key={e.id}>
                    <TableCell>
                      <Link to="/flows/$id/ejecuciones/$executionId" params={{ id: e.flowId, executionId: e.id }} className="font-mono text-xs hover:text-accent">
                        {fmtDate(e.startedAt ?? e.createdAt)}
                      </Link>
                    </TableCell>
                    <TableCell>
                      <Link to="/flows/$id" params={{ id: e.flowId }} className="font-medium hover:text-accent">
                        {e.flowName}
                      </Link>
                      <span className="ml-1.5 font-mono text-[11px] text-fg-subtle">v{e.flowVersion}</span>
                    </TableCell>
                    <TableCell className="text-fg-muted">
                      <Link to="/procesos/$id" params={{ id: e.processId }} className="hover:text-fg">
                        {e.processTitle}
                      </Link>
                    </TableCell>
                    <TableCell>
                      <StatusBadge status={e.status} />
                    </TableCell>
                    <TableCell className="text-xs text-fg-muted">
                      {TRIGGER_LABEL[e.triggeredBy] ?? e.triggeredBy}
                      {e.scheduledFor && <span className="block font-mono text-[11px] text-fg-subtle">{fmtDate(e.scheduledFor)}</span>}
                    </TableCell>
                    <TableCell className="font-mono text-xs text-fg-subtle">{fmtDate(e.finishedAt)}</TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
          {list.hasNextPage && (
            <div className="flex justify-center">
              <Button variant="outline" size="sm" onClick={() => void list.fetchNextPage()} disabled={list.isFetchingNextPage}>
                {list.isFetchingNextPage && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
                Cargar más
              </Button>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
