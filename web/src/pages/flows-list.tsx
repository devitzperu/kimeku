import { Link, useNavigate, useSearch } from "@tanstack/react-router"
import { Activity, Loader2, Plus, Webhook, Workflow } from "lucide-react"
import { useFlowList } from "@/api/flows"
import { useRole } from "@/api/lookups"
import { useProcessList } from "@/api/processes"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { ErrorBlock, fromNow, LoadingBlock } from "@/components/work/common"
import { ProcessPicker } from "@/components/work/process-picker"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { SECTIONS } from "./sections"

export function FlowsListPage() {
  const def = SECTIONS.flows
  const { processId } = useSearch({ from: "/_app/flows" })
  const navigate = useNavigate({ from: "/flows" })
  const { canWrite } = useRole()
  const list = useFlowList(processId)
  const processes = useProcessList()
  const titles = new Map((processes.data?.items ?? []).map((p) => [p.id, p.title]))
  const items = list.data?.pages.flatMap((p) => p.items) ?? []

  return (
    <div className="space-y-8 animate-fade-in">
      <PageHeader
        ribbon={def.ribbon}
        title={def.title}
        description={def.description}
        actions={
          <>
            <Button asChild size="sm" variant="outline">
              <Link to="/flows/ejecuciones" search={{ processId }}>
                <Activity className="h-3.5 w-3.5" aria-hidden />
                Ejecuciones
              </Link>
            </Button>
            {canWrite && (
              <Button asChild size="sm">
                <Link to="/flows/nuevo" search={{ processId }}>
                  <Plus className="h-3.5 w-3.5" aria-hidden />
                  Nuevo flujo
                </Link>
              </Button>
            )}
          </>
        }
      />

      <div className="max-w-sm">
        <ProcessPicker
          value={processId ?? null}
          onChange={(id) => void navigate({ search: { processId: id ?? undefined }, replace: true })}
          allowNone
          noneLabel="Todos los procesos"
          ariaLabel="Filtrar por proceso"
        />
      </div>

      {list.isPending ? (
        <LoadingBlock rows={5} label="Cargando flujos" />
      ) : list.isError ? (
        <ErrorBlock error={list.error} onRetry={() => void list.refetch()} />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<Workflow className="h-5 w-5" />}
          title={processId ? "Sin flujos para este proceso" : def.emptyTitle}
          description={def.emptyDescription}
        />
      ) : (
        <div className="space-y-3">
          <div className="overflow-x-auto rounded-lg border border-border bg-elevated">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Flujo</TableHead>
                  <TableHead>Proceso</TableHead>
                  <TableHead>Estado</TableHead>
                  <TableHead>Versión</TableHead>
                  <TableHead>Actualizado</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((f) => (
                  <TableRow key={f.id}>
                    <TableCell>
                      <Link to="/flows/$id" params={{ id: f.id }} className="inline-flex items-center gap-2 font-medium hover:text-accent">
                        {f.name}
                        {f.hasWebhook && <Webhook className="h-3 w-3 text-fg-subtle" aria-label="Con webhook" />}
                      </Link>
                    </TableCell>
                    <TableCell className="text-fg-muted">
                      <Link to="/procesos/$id" params={{ id: f.processId }} className="hover:text-fg">
                        {titles.get(f.processId) ?? "Proceso"}
                      </Link>
                    </TableCell>
                    <TableCell>
                      <Badge variant={f.active ? "success" : "outline"}>{f.active ? "activo" : "inactivo"}</Badge>
                    </TableCell>
                    <TableCell className="font-mono text-xs">v{f.version}</TableCell>
                    <TableCell className="text-xs text-fg-muted">{fromNow(f.updatedAt)}</TableCell>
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
