import * as React from "react"
import { useParams } from "@tanstack/react-router"
import { ChevronDown, Loader2, UserCheck, XCircle } from "lucide-react"
import { type NodeExecution, useExecution, useExecutionActions, useFlow } from "@/api/flows"
import { useRole } from "@/api/lookups"
import { NODE_LABELS } from "@/components/flows/flow-model"
import { PageHeader } from "@/components/layout/page-header"
import { BackLink, ConfirmDialog, ErrorBlock, fmtDate, JsonBlock, LoadingBlock, Section, StatusBadge } from "@/components/work/common"
import { Button } from "@/components/ui/button"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { cn } from "@/lib/utils"

const ACTIVE = new Set(["PENDING", "RUNNING", "WAITING_INPUT"])

export function FlowExecutionPage() {
  const { id: flowId, executionId } = useParams({ from: "/_app/flows/$id/ejecuciones/$executionId" })
  const { canWrite } = useRole()
  const exec = useExecution(executionId)
  const flow = useFlow(flowId)
  const actions = useExecutionActions(executionId)
  const [cancelling, setCancelling] = React.useState(false)

  const back = <BackLink to="/flows/$id" params={{ id: flowId }} label={flow.data?.name ?? "Flujo"} />
  if (exec.isPending)
    return (
      <div className="space-y-6">
        {back}
        <LoadingBlock rows={6} label="Cargando ejecución" />
      </div>
    )
  if (exec.isError)
    return (
      <div className="space-y-6">
        {back}
        <ErrorBlock error={exec.error} onRetry={() => void exec.refetch()} />
      </div>
    )
  const e = exec.data
  // Etiquetas de los nodos según la definición actual (si el nodo sigue existiendo).
  const labels = new Map(
    (flow.data?.nodes ?? []).map((n) => {
      const o = n as { id?: string; data?: { label?: string } }
      return [o.id ?? "", o.data?.label ?? ""]
    }),
  )
  const nodes = e.nodes.toSorted((a, b) => (a.startedAt ?? "").localeCompare(b.startedAt ?? ""))

  return (
    <div className="space-y-6 animate-fade-in">
      {back}
      <PageHeader
        ribbon={`Ejecución · v${e.flowVersion} · ${e.triggeredBy}`}
        title={`Ejecución del ${fmtDate(e.createdAt)}`}
        description={
          <span className="inline-flex flex-wrap items-center gap-2">
            <StatusBadge status={e.status} />
            {e.startedAt && <span>inicio {fmtDate(e.startedAt)}</span>}
            {e.finishedAt && <span>· fin {fmtDate(e.finishedAt)}</span>}
            {e.attempts > 1 && <span>· {e.attempts} intentos</span>}
            {ACTIVE.has(e.status) && <Loader2 className="h-3.5 w-3.5 animate-spin text-fg-subtle" aria-label="Actualizando" />}
          </span>
        }
        actions={
          canWrite &&
          ACTIVE.has(e.status) && (
            <Button size="sm" variant="outline" onClick={() => setCancelling(true)}>
              <XCircle className="h-3.5 w-3.5" aria-hidden />
              Cancelar ejecución
            </Button>
          )
        }
      />

      {e.error && (
        <p role="alert" className="rounded-md border border-danger/30 bg-danger-subtle px-3 py-2 text-sm text-danger">
          {e.error}
        </p>
      )}

      <div className="grid gap-8 lg:grid-cols-[1fr_360px]">
        <Section title={`Nodos · ${nodes.length}`}>
          {nodes.length === 0 ? (
            <p className="text-sm text-fg-muted">Todavía no se ha ejecutado ningún nodo.</p>
          ) : (
            <ol className="relative space-y-3 border-l border-border pl-6">
              {nodes.map((n) => (
                <NodeRow
                  key={n.id}
                  node={n}
                  label={labels.get(n.nodeId) || n.nodeId}
                  canComplete={canWrite && e.status === "WAITING_INPUT"}
                  completing={actions.complete.isPending && actions.complete.variables?.nodeId === n.nodeId}
                  onComplete={(comment, output) => actions.complete.mutateAsync({ nodeId: n.nodeId, comment, output })}
                />
              ))}
            </ol>
          )}
        </Section>
        <div className="space-y-6">
          <Section title="Entrada">
            <JsonBlock value={e.input} />
          </Section>
          <Section title="Resultado">
            <JsonBlock value={e.output} />
          </Section>
        </div>
      </div>

      <ConfirmDialog
        open={cancelling}
        onOpenChange={setCancelling}
        title="¿Cancelar la ejecución?"
        description="Los nodos pendientes no se ejecutarán. Queda registrada como cancelada."
        confirmLabel="Cancelar ejecución"
        destructive
        pending={actions.cancel.isPending}
        onConfirm={() => actions.cancel.mutate(undefined, { onSuccess: () => setCancelling(false) })}
      />
    </div>
  )
}

function NodeRow({
  node,
  label,
  canComplete,
  completing,
  onComplete,
}: {
  node: NodeExecution
  label: string
  canComplete: boolean
  completing: boolean
  onComplete: (comment: string, output: unknown) => Promise<unknown>
}) {
  const [open, setOpen] = React.useState(node.status === "FAILED" || node.status === "WAITING_INPUT")
  const waiting = node.status === "WAITING_INPUT" && node.nodeType === "human_task"
  return (
    <li className="relative" data-status={node.status}>
      <span
        className={cn(
          "absolute -left-[31px] top-2 h-3 w-3 rounded-full border-2 border-bg",
          node.status === "COMPLETED" ? "bg-success" : node.status === "FAILED" ? "bg-danger" : node.status === "WAITING_INPUT" ? "bg-warning" : "bg-fg-subtle",
        )}
        aria-hidden
      />
      <div className="space-y-2 rounded-md border border-border bg-elevated px-3 py-2">
        <div className="flex flex-wrap items-center gap-2">
          <span className="text-sm font-medium">{label}</span>
          <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">{NODE_LABELS[node.nodeType as keyof typeof NODE_LABELS] ?? node.nodeType}</span>
          <StatusBadge status={node.status} />
          {node.attempt > 1 && <span className="font-mono text-[10px] text-fg-subtle">intento {node.attempt}</span>}
          <span className="ml-auto font-mono text-[10px] text-fg-subtle">{fmtDate(node.startedAt, "HH:mm:ss")}</span>
        </div>
        {node.error && <p className="text-xs text-danger">{node.error}</p>}
        {node.completedBy && <p className="text-xs text-fg-muted">Completada por {node.completedBy}</p>}
        {waiting && canComplete && <HumanTaskForm completing={completing} onComplete={onComplete} />}
        <Button variant="ghost" size="sm" className="-ml-2 h-7 text-xs" aria-expanded={open} onClick={() => setOpen((o) => !o)}>
          <ChevronDown className={cn("h-3 w-3 transition-transform", open && "rotate-180")} aria-hidden />
          {open ? "Ocultar datos" : "Ver datos"}
        </Button>
        {open && (
          <div className="grid gap-2 md:grid-cols-2">
            <div>
              <p className="mb-1 font-mono text-[10px] uppercase tracking-wider text-fg-subtle">Entrada</p>
              <JsonBlock value={node.input} />
            </div>
            <div>
              <p className="mb-1 font-mono text-[10px] uppercase tracking-wider text-fg-subtle">Salida</p>
              <JsonBlock value={node.output} />
            </div>
          </div>
        )}
      </div>
    </li>
  )
}

/** Completar una tarea humana: comentario y salida opcional en JSON (queda en `nodes.<id>`). */
function HumanTaskForm({ completing, onComplete }: { completing: boolean; onComplete: (comment: string, output: unknown) => Promise<unknown> }) {
  const [comment, setComment] = React.useState("")
  const [output, setOutput] = React.useState("")
  const [error, setError] = React.useState<string | null>(null)
  const id = React.useId()
  return (
    <form
      className="space-y-2 rounded-md border border-warning/40 bg-warning-subtle/40 p-3"
      onSubmit={async (e) => {
        e.preventDefault()
        let parsed: unknown = undefined
        if (output.trim()) {
          try {
            parsed = JSON.parse(output)
          } catch {
            return setError("La salida no es JSON válido")
          }
        }
        setError(null)
        try {
          await onComplete(comment, parsed)
        } catch {
          // El error ya se muestra con un aviso.
        }
      }}
      aria-label="Completar tarea humana"
    >
      <p className="flex items-center gap-1.5 text-sm font-medium">
        <UserCheck className="h-3.5 w-3.5" aria-hidden />
        Esta tarea espera a una persona
      </p>
      <div className="space-y-1">
        <Label htmlFor={`${id}-c`}>Comentario</Label>
        <Textarea id={`${id}-c`} value={comment} onChange={(e) => setComment(e.target.value)} className="min-h-[50px]" />
      </div>
      <div className="space-y-1">
        <Label htmlFor={`${id}-o`}>Datos de salida (JSON, opcional)</Label>
        <Textarea id={`${id}-o`} value={output} onChange={(e) => setOutput(e.target.value)} className="min-h-[50px] font-mono text-xs" spellCheck={false} placeholder='{"aprobado": true}' />
        {error && <p className="text-xs text-danger">{error}</p>}
      </div>
      <Button type="submit" size="sm" disabled={completing}>
        {completing && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
        Completar y continuar
      </Button>
    </form>
  )
}
