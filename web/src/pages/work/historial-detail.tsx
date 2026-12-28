import * as React from "react"
import { Link, useNavigate, useParams } from "@tanstack/react-router"
import { CheckCircle2, Loader2, Play, Trash2, XCircle } from "lucide-react"
import { type HistorialOp, type StepOp, useHistorial, useHistorialActions, useHistorialActivity } from "@/api/historial"
import { useRole } from "@/api/lookups"
import { ActivityTimeline } from "@/components/activity/activity-timeline"
import { StepCard } from "@/components/historial/step-card"
import { BackLink, ConfirmDialog, ErrorBlock, fmtDate, LoadingBlock, Section, StatusBadge } from "@/components/work/common"
import { Button } from "@/components/ui/button"
import { Progress } from "./historial-list"

const OPEN = new Set(["PENDING", "IN_PROGRESS"])

export function HistorialPage() {
  const { id } = useParams({ from: "/_app/historial/$id" })
  const navigate = useNavigate()
  const { canWrite, isAdmin, userId } = useRole()
  const h = useHistorial(id)
  const actions = useHistorialActions(id)
  const { timeline } = useHistorialActivity(id)
  const [confirm, setConfirm] = React.useState<HistorialOp | "delete" | null>(null)
  const [pendingStep, setPendingStep] = React.useState<{ id: string; op: StepOp } | null>(null)

  if (h.isPending)
    return (
      <div className="space-y-6">
        <BackLink to="/historial" label="Historial" />
        <LoadingBlock rows={6} label="Cargando ejecución" />
      </div>
    )
  if (h.isError)
    return (
      <div className="space-y-6">
        <BackLink to="/historial" label="Historial" />
        <ErrorBlock error={h.error} onRetry={() => void h.refetch()} />
      </div>
    )

  const d = h.data
  const isOwner = Boolean(userId && d.ownerId === userId)
  const canAct = (isAdmin || (canWrite && isOwner)) && OPEN.has(d.status)
  const steps = d.steps.toSorted((a, b) => a.position - b.position)

  const runOp = (op: HistorialOp) => actions.run.mutate(op, { onSuccess: () => setConfirm(null) })

  return (
    <div className="space-y-6 animate-fade-in">
      <BackLink to="/historial" label="Historial" />
      <div className="flex flex-col gap-4 border-b border-border pb-6 md:flex-row md:items-end md:justify-between">
        <div className="min-w-0 space-y-2">
          <p className="font-mono text-[10px] uppercase tracking-widest text-fg-subtle">◆ Ejecución · creada {fmtDate(d.createdAt)}</p>
          <h1 className="text-2xl font-semibold tracking-tight md:text-3xl">{d.title}</h1>
          <p className="text-sm text-fg-muted">
            Proceso{" "}
            <Link to="/procesos/$id" params={{ id: d.processId }} className="text-fg hover:text-accent">
              {d.processTitle}
            </Link>
            {d.processVersion ? <span className="font-mono text-[11px] text-fg-subtle"> (v{d.processVersion} al iniciar)</span> : null} · responsable{" "}
            {d.ownerName ?? "—"}
          </p>
          <div className="flex flex-wrap items-center gap-3">
            <StatusBadge status={d.status} />
            <Progress done={d.stepsDone} total={d.stepsTotal} />
            {d.startedAt && <span className="font-mono text-[10px] text-fg-subtle">inicio {fmtDate(d.startedAt)}</span>}
            {d.finishedAt && <span className="font-mono text-[10px] text-fg-subtle">fin {fmtDate(d.finishedAt)}</span>}
          </div>
        </div>
        {canAct && (
          <div className="flex flex-wrap gap-2">
            {d.status === "PENDING" && (
              <Button size="sm" onClick={() => runOp("start")} disabled={actions.run.isPending}>
                {actions.run.isPending ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <Play className="h-3.5 w-3.5" aria-hidden />}
                Iniciar
              </Button>
            )}
            {d.status === "IN_PROGRESS" && (
              <Button size="sm" onClick={() => setConfirm("finish")}>
                <CheckCircle2 className="h-3.5 w-3.5" aria-hidden />
                Finalizar
              </Button>
            )}
            <Button size="sm" variant="outline" onClick={() => setConfirm("cancel")}>
              <XCircle className="h-3.5 w-3.5" aria-hidden />
              Cancelar ejecución
            </Button>
          </div>
        )}
        {isAdmin && (
          <Button size="icon-sm" variant="ghost" className="text-danger" onClick={() => setConfirm("delete")} aria-label="Eliminar ejecución">
            <Trash2 className="h-3.5 w-3.5" />
          </Button>
        )}
      </div>

      {d.notes && <p className="whitespace-pre-wrap rounded-md border border-border bg-elevated px-4 py-3 text-sm">{d.notes}</p>}

      <div className="grid gap-8 lg:grid-cols-[1fr_380px]">
        <Section title={`Pasos · ${steps.length}`}>
          <ol className="space-y-3">
            {steps.map((s, i) => (
              <StepCard
                key={s.id}
                step={s}
                index={i}
                canAct={canAct}
                canComment={canWrite}
                pendingOp={pendingStep?.id === s.id ? pendingStep.op : null}
                onTransition={async (op, notes) => {
                  setPendingStep({ id: s.id, op })
                  try {
                    await actions.step.mutateAsync({ stepId: s.id, op, notes })
                    return true
                  } catch {
                    return false
                  } finally {
                    setPendingStep(null)
                  }
                }}
                onComment={async (content) => {
                  try {
                    await actions.comment.mutateAsync({ stepId: s.id, content })
                    return true
                  } catch {
                    return false
                  }
                }}
                onAttach={async (fileIds) => {
                  try {
                    await actions.attach.mutateAsync({ stepId: s.id, fileIds })
                    return true
                  } catch {
                    return false
                  }
                }}
              />
            ))}
          </ol>
        </Section>
        <Section title="Trazabilidad de la ejecución">
          <ActivityTimeline {...timeline} emptyText="Sin movimientos todavía" />
        </Section>
      </div>

      <ConfirmDialog
        open={confirm === "finish" || confirm === "cancel"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title={confirm === "finish" ? "¿Finalizar la ejecución?" : "¿Cancelar la ejecución?"}
        description={
          confirm === "finish"
            ? "Los pasos que queden pendientes se mantienen como están. Después no se podrán cambiar."
            : "Queda registrada como cancelada; no se borra."
        }
        confirmLabel={confirm === "finish" ? "Finalizar" : "Cancelar ejecución"}
        destructive={confirm === "cancel"}
        pending={actions.run.isPending}
        onConfirm={() => (confirm === "finish" || confirm === "cancel") && runOp(confirm)}
      />
      <ConfirmDialog
        open={confirm === "delete"}
        onOpenChange={(o) => !o && setConfirm(null)}
        title="¿Eliminar esta ejecución?"
        description="Se borra del historial. La actividad registrada se conserva en el registro de auditoría."
        confirmLabel="Eliminar"
        destructive
        pending={actions.remove.isPending}
        onConfirm={() => actions.remove.mutate(undefined, { onSuccess: () => void navigate({ to: "/historial", search: {} }) })}
      />
    </div>
  )
}
