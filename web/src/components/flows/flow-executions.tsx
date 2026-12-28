import * as React from "react"
import { Link } from "@tanstack/react-router"
import { Loader2 } from "lucide-react"
import { useFlowExecutions } from "@/api/flows"
import { EmptyLine, ErrorBlock, fmtDate, LoadingBlock, StatusBadge } from "@/components/work/common"
import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"

const ALL = "__all__"
export const EXECUTION_STATUSES = [
  { value: "PENDING", label: "Pendiente" },
  { value: "RUNNING", label: "Ejecutando" },
  { value: "WAITING_INPUT", label: "Esperando a una persona" },
  { value: "COMPLETED", label: "Completado" },
  { value: "FAILED", label: "Falló" },
  { value: "CANCELLED", label: "Cancelado" },
]
export const TRIGGER_LABEL: Record<string, string> = { manual: "manual", api: "API", webhook: "webhook", cron: "programado (cron)" }

export function FlowExecutions({ flowId }: { flowId: string }) {
  const [status, setStatus] = React.useState<string | undefined>()
  const list = useFlowExecutions(flowId, status)
  const items = list.data?.pages.flatMap((p) => p.items) ?? []
  return (
    <div className="space-y-4">
      <Select value={status ?? ALL} onValueChange={(v) => setStatus(v === ALL ? undefined : v)}>
        <SelectTrigger className="w-60" aria-label="Filtrar por estado">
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
      {list.isPending ? (
        <LoadingBlock />
      ) : list.isError ? (
        <ErrorBlock error={list.error} onRetry={() => void list.refetch()} />
      ) : items.length === 0 ? (
        <EmptyLine>Sin ejecuciones{status ? " con ese estado" : ""}.</EmptyLine>
      ) : (
        <>
          <div className="overflow-x-auto rounded-lg border border-border bg-elevated">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Inicio</TableHead>
                  <TableHead>Estado</TableHead>
                  <TableHead>Versión</TableHead>
                  <TableHead>Disparador</TableHead>
                  <TableHead>Fin</TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((e) => (
                  <TableRow key={e.id}>
                    <TableCell>
                      <Link to="/flows/$id/ejecuciones/$executionId" params={{ id: flowId, executionId: e.id }} className="font-mono text-xs hover:text-accent">
                        {fmtDate(e.startedAt ?? e.createdAt)}
                      </Link>
                    </TableCell>
                    <TableCell>
                      <StatusBadge status={e.status} />
                    </TableCell>
                    <TableCell className="font-mono text-xs">v{e.flowVersion}</TableCell>
                    <TableCell className="text-xs text-fg-muted">{TRIGGER_LABEL[e.triggeredBy] ?? e.triggeredBy}</TableCell>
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
        </>
      )}
    </div>
  )
}
