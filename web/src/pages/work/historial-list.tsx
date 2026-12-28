import * as React from "react"
import { Link, useNavigate, useSearch } from "@tanstack/react-router"
import { Clock, Loader2, Play } from "lucide-react"
import type { Schemas } from "@/api/client"
import { useHistorialList } from "@/api/historial"
import { useRole, useUsers } from "@/api/lookups"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { ErrorBlock, fmtDate, LoadingBlock, StatusBadge } from "@/components/work/common"
import { ProcessPicker } from "@/components/work/process-picker"
import { StartExecutionDialog } from "@/components/work/start-execution-dialog"
import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { SECTIONS } from "@/pages/sections"

const ALL = "__all__"
const STATUSES: { value: Schemas["HistorialStatus"]; label: string }[] = [
  { value: "PENDING", label: "Pendiente" },
  { value: "IN_PROGRESS", label: "En curso" },
  { value: "COMPLETED", label: "Completado" },
  { value: "CANCELLED", label: "Cancelado" },
]

export function HistorialListPage() {
  const def = SECTIONS.historial
  const filters = useSearch({ from: "/_app/historial" })
  const navigate = useNavigate({ from: "/historial" })
  const { canWrite } = useRole()
  const users = useUsers()
  const list = useHistorialList(filters)
  const [starting, setStarting] = React.useState(false)
  const items = list.data?.pages.flatMap((p) => p.items) ?? []
  const setFilter = (patch: Partial<typeof filters>) => void navigate({ search: { ...filters, ...patch }, replace: true })
  const filtered = Boolean(filters.processId || filters.status || filters.ownerId)

  return (
    <div className="space-y-8 animate-fade-in">
      <PageHeader
        ribbon={def.ribbon}
        title={def.title}
        description={def.description}
        actions={
          canWrite && (
            <Button size="sm" onClick={() => setStarting(true)}>
              <Play className="h-3.5 w-3.5" aria-hidden />
              Iniciar ejecución
            </Button>
          )
        }
      />

      <fieldset className="grid gap-3 sm:grid-cols-3" aria-label="Filtros">
        <ProcessPicker
          value={filters.processId ?? null}
          onChange={(processId) => setFilter({ processId: processId ?? undefined })}
          allowNone
          noneLabel="Todos los procesos"
          ariaLabel="Filtrar por proceso"
        />
        <Select value={filters.status ?? ALL} onValueChange={(v) => setFilter({ status: STATUSES.find((st) => st.value === v)?.value })}>
          <SelectTrigger aria-label="Filtrar por estado">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>Todos los estados</SelectItem>
            {STATUSES.map((s) => (
              <SelectItem key={s.value} value={s.value}>
                {s.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Select value={filters.ownerId ?? ALL} onValueChange={(v) => setFilter({ ownerId: v === ALL ? undefined : v })}>
          <SelectTrigger aria-label="Filtrar por responsable">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>Todas las personas</SelectItem>
            {(users.data ?? []).map((u) => (
              <SelectItem key={u.id} value={u.id}>
                {u.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </fieldset>

      {list.isPending ? (
        <LoadingBlock rows={6} label="Cargando ejecuciones" />
      ) : list.isError ? (
        <ErrorBlock error={list.error} onRetry={() => void list.refetch()} />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<Clock className="h-5 w-5" />}
          title={filtered ? "Sin resultados" : def.emptyTitle}
          description={filtered ? "Ninguna ejecución coincide con los filtros." : def.emptyDescription}
        />
      ) : (
        <div className="space-y-3">
          <div className="overflow-x-auto rounded-lg border border-border bg-elevated">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Ejecución</TableHead>
                  <TableHead>Proceso</TableHead>
                  <TableHead>Estado</TableHead>
                  <TableHead>Avance</TableHead>
                  <TableHead>Responsable</TableHead>
                  <TableHead>Inicio</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((h) => (
                  <TableRow key={h.id}>
                    <TableCell>
                      <Link to="/historial/$id" params={{ id: h.id }} className="font-medium hover:text-accent">
                        {h.title}
                      </Link>
                    </TableCell>
                    <TableCell className="text-fg-muted">
                      {h.processTitle}
                      {h.processVersion ? <span className="ml-1 font-mono text-[10px] text-fg-subtle">v{h.processVersion}</span> : null}
                    </TableCell>
                    <TableCell>
                      <StatusBadge status={h.status} />
                    </TableCell>
                    <TableCell>
                      <Progress done={h.stepsDone} total={h.stepsTotal} />
                    </TableCell>
                    <TableCell className="text-fg-muted">{h.ownerName ?? "—"}</TableCell>
                    <TableCell className="font-mono text-[11px] text-fg-subtle">{fmtDate(h.startedAt ?? h.createdAt)}</TableCell>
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

      <StartExecutionDialog open={starting} onOpenChange={setStarting} />
    </div>
  )
}

export function Progress({ done, total }: { done: number; total: number }) {
  const pct = total > 0 ? Math.round((done / total) * 100) : 0
  return (
    <div className="flex items-center gap-2" aria-label={`${done} de ${total} pasos`}>
      <div className="h-1.5 w-20 overflow-hidden rounded-full bg-muted">
        <div className="h-full rounded-full bg-accent" style={{ width: `${pct}%` }} />
      </div>
      <span className="font-mono text-[10px] text-fg-subtle">
        {done}/{total}
      </span>
    </div>
  )
}
