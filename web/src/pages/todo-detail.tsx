import * as React from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useParams } from "@tanstack/react-router"
import { ArrowLeft, Pencil, PlayCircle, Trash2 } from "lucide-react"
import { toast } from "sonner"
import { api, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { ActivityTimeline, type ActivityItem } from "@/components/activity/activity-timeline"
import { qk } from "@/components/admin/catalog"
import { TagChip } from "@/components/admin/color-picker"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { ErrorPanel, LoadingRows } from "@/components/admin/query-state"
import { PageHeader } from "@/components/layout/page-header"
import { describeRRule } from "@/components/todos/recurrence"
import { TodoDialog } from "@/components/todos/todo-dialog"
import { availableTransitions, EVENT_LABEL, PRIORITY_LABEL, statusMeta, TRANSITIONS, type TransitionAction } from "@/components/todos/todo-meta"
import { TransitionDialog } from "@/components/todos/transition-dialog"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent } from "@/components/ui/card"
import { formatDateTime } from "@/lib/utils"

export function TodoDetailPage() {
  const { id = "" } = useParams({ strict: false })
  const qc = useQueryClient()
  const navigate = useNavigate()
  const [editing, setEditing] = React.useState(false)
  const [deleting, setDeleting] = React.useState(false)
  const [action, setAction] = React.useState<TransitionAction | null>(null)

  const todo = useQuery({ queryKey: qk.todo(id), queryFn: () => unwrap(api.GET("/api/todos/{id}", { params: { path: { id } } })) })
  const events = useQuery({
    queryKey: qk.todoEvents(id),
    queryFn: () => unwrap(api.GET("/api/todos/{id}/events", { params: { path: { id } } })),
    enabled: todo.isSuccess,
  })
  const del = useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/todos/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.todos })
      toast.success("Actividad eliminada")
      void navigate({ to: "/todos" })
    },
  })

  const startHistorial = useMutation({
    mutationFn: () => unwrap(api.POST("/api/todos/{id}/start-historial", { params: { path: { id } } })),
    onSuccess: (r) => {
      qc.setQueryData(qk.todo(id), r.todo)
      void qc.invalidateQueries({ queryKey: qk.todos })
      void qc.invalidateQueries({ queryKey: ["historial"] })
      toast.success("Ejecución iniciada")
      void navigate({ to: "/historial/$id", params: { id: r.historialId } })
    },
  })

  const back = (
    <Button asChild variant="ghost" size="sm" className="-ml-3">
      <Link to="/todos">
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden />
        <span className="font-mono text-[11px] uppercase tracking-wider">Actividades</span>
      </Link>
    </Button>
  )

  if (todo.isPending) return <div className="space-y-4">{back}<LoadingRows rows={3} /></div>
  if (todo.error) return <div className="space-y-4">{back}<ErrorPanel error={todo.error} onRetry={() => void todo.refetch()} /></div>

  const t = todo.data
  // Capacidades calculadas por el servidor con `can()` (solo el dueño edita y cambia el estado).
  const { canEdit, canTransition } = t
  const canStartHistorial = canTransition && Boolean(t.processId) && !t.historialId && (t.status === "PENDING" || t.status === "IN_PROGRESS")
  const timeline: ActivityItem[] = (events.data ?? [])
    .map((e) => ({
      id: e.id,
      action: EVENT_LABEL[e.type] ?? e.type.toLowerCase(),
      actor: e.actor ? { id: e.actor.id, name: e.actor.name } : null,
      createdAt: e.createdAt,
      reason: e.reason,
    }))
    .sort((a, b) => b.createdAt.localeCompare(a.createdAt))

  const rows: [string, React.ReactNode][] = [
    ["Estado", <Badge key="s" variant={statusMeta(t.status).variant}>{statusMeta(t.status).label}</Badge>],
    ["Prioridad", PRIORITY_LABEL[t.priority] ?? t.priority],
    ["Responsable", t.ownerName],
    ["Vence", formatDateTime(t.dueAt)],
    ["Alarma", t.alarmAt ? `${formatDateTime(t.alarmAt)}${t.alarmSentAt ? " (enviada)" : ""}` : "—"],
    ["Recurrencia", describeRRule(t.rrule)],
    [
      "Proceso",
      t.processId ? (
        <Link key="p" to="/procesos/$id" params={{ id: t.processId }} className="text-accent hover:underline">
          {t.processTitle ?? "Ver proceso"}
        </Link>
      ) : (
        "—"
      ),
    ],
    [
      "Ejecución",
      t.historialId ? (
        <Link key="h" to="/historial/$id" params={{ id: t.historialId }} className="text-accent hover:underline">
          Ver ejecución{t.historialStatus ? ` (${statusMeta(t.historialStatus).label.toLowerCase()})` : ""}
        </Link>
      ) : (
        "—"
      ),
    ],
    ["Portal del cliente", t.visibleToClient ? `Visible para ${t.clientName ?? "el cliente"}` : "No visible"],
    ["Completada", formatDateTime(t.completedAt)],
    ["Creada", formatDateTime(t.createdAt)],
  ]

  return (
    <div className="space-y-6 animate-fade-in">
      {back}
      <PageHeader
        ribbon="06 · Actividad"
        title={t.title}
        description={t.description ?? undefined}
        actions={
          canEdit || canTransition ? (
            <>
              {canStartHistorial && (
                <Button variant="outline" size="sm" onClick={() => startHistorial.mutate()} disabled={startHistorial.isPending}>
                  <PlayCircle aria-hidden />
                  Iniciar ejecución del proceso
                </Button>
              )}
              {canTransition &&
                availableTransitions(t.status).map((a) => (
                  <Button key={a} variant={a === "complete" ? "default" : "outline"} size="sm" onClick={() => setAction(a)}>
                    {TRANSITIONS[a].label}
                  </Button>
                ))}
              {canEdit && (
                <>
                  <Button variant="outline" size="icon-sm" onClick={() => setEditing(true)} aria-label="Editar">
                    <Pencil aria-hidden />
                  </Button>
                  <Button variant="outline" size="icon-sm" onClick={() => setDeleting(true)} aria-label="Eliminar">
                    <Trash2 aria-hidden />
                  </Button>
                </>
              )}
            </>
          ) : undefined
        }
      />
      <div className="grid gap-6 lg:grid-cols-[minmax(0,1fr)_minmax(0,1.3fr)]">
        <Card>
          <CardContent className="pt-6">
            <dl className="grid grid-cols-[8rem_1fr] gap-x-4 gap-y-2.5 text-sm">
              {rows.map(([k, v]) => (
                <React.Fragment key={k}>
                  <dt className="text-fg-muted">{k}</dt>
                  <dd className="min-w-0 break-words">{v}</dd>
                </React.Fragment>
              ))}
              {t.tags.length > 0 && (
                <>
                  <dt className="text-fg-muted">Etiquetas</dt>
                  <dd className="flex flex-wrap gap-1">
                    {t.tags.map((tag) => (
                      <TagChip key={tag.id} name={tag.name} color={tag.color} />
                    ))}
                  </dd>
                </>
              )}
            </dl>
          </CardContent>
        </Card>
        <section aria-label="Línea de tiempo" className="space-y-3">
          <h2 className="font-mono text-[10px] uppercase tracking-widest text-fg-subtle">Línea de tiempo</h2>
          <ActivityTimeline
            items={timeline}
            loading={events.isPending}
            error={events.error ? errorMessage(events.error) : null}
            emptyText="Sin transiciones todavía"
          />
        </section>
      </div>
      <TodoDialog open={editing} onOpenChange={setEditing} todo={t} />
      <TransitionDialog todo={action ? t : null} action={action} onOpenChange={(o) => !o && setAction(null)} />
      <ConfirmDialog
        open={deleting}
        onOpenChange={setDeleting}
        title="Eliminar actividad"
        description={`Se eliminará «${t.title}».`}
        onConfirm={() => del.mutateAsync()}
      />
    </div>
  )
}
