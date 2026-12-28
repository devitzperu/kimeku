import { useQuery } from "@tanstack/react-query"
import { Link, useParams } from "@tanstack/react-router"
import { ArrowLeft, FileText, Inbox, Layers, Radio, WifiOff } from "lucide-react"
import { api, unwrap } from "@/api/client"
import { ErrorPanel, LoadingRows } from "@/components/admin/query-state"
import { relativeTime } from "@/components/admin/format"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { type PortalTodo, type StreamStatus } from "@/components/portal/portal-stream"
import { portalProcessesKey, portalTodosKey, usePortalStream } from "@/components/portal/use-portal-stream"
import { MarkdownView } from "@/components/shared/markdown-view"
import { statusMeta } from "@/components/todos/todo-meta"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardHeader, CardTitle } from "@/components/ui/card"
import { cn, formatDateTime } from "@/lib/utils"

const STREAM_TEXT: Record<StreamStatus, string> = {
  connecting: "Conectando…",
  live: "En vivo",
  retrying: "Reconectando…",
  limited: "Demasiadas pestañas abiertas con el portal",
  closed: "Sin actualizaciones en vivo",
}

export function StreamNotice({ status, retryInMs }: { status: StreamStatus; retryInMs?: number }) {
  const live = status === "live"
  return (
    <output
      aria-live="polite"
      className={cn(
        "inline-flex items-center gap-1.5 rounded-full border px-2.5 py-1 font-mono text-[10px] uppercase tracking-wider",
        live ? "border-success/30 text-success" : status === "limited" ? "border-warning/40 text-warning" : "border-border text-fg-muted",
      )}
    >
      {live ? <Radio className="h-3 w-3" aria-hidden /> : <WifiOff className="h-3 w-3" aria-hidden />}
      {STREAM_TEXT[status]}
      {status === "limited" && (
        <span className="normal-case tracking-normal">
          {" "}
          — cierra alguna; reintentaremos{retryInMs ? ` en ${Math.round(retryInMs / 1000)} s` : ""}
        </span>
      )}
    </output>
  )
}

export function PortalHome() {
  const stream = usePortalStream()
  const todos = useQuery({ queryKey: portalTodosKey, queryFn: () => unwrap(api.GET("/api/portal/todos")) })
  const processes = useQuery({ queryKey: portalProcessesKey, queryFn: () => unwrap(api.GET("/api/portal/processes")) })
  const open = (todos.data ?? []).filter((t) => t.status === "PENDING" || t.status === "IN_PROGRESS")
  const closed = (todos.data ?? []).filter((t) => !(t.status === "PENDING" || t.status === "IN_PROGRESS"))

  return (
    <div className="space-y-8 animate-fade-in">
      <PageHeader
        ribbon="Portal"
        title="Tus solicitudes"
        description="El avance de las actividades y los procesos que el equipo comparte contigo."
        actions={<StreamNotice {...stream} />}
      />
      <section className="space-y-3" aria-labelledby="portal-todos">
        <h2 id="portal-todos" className="text-sm font-semibold">
          Actividades
        </h2>
        {todos.isPending ? (
          <LoadingRows rows={3} />
        ) : todos.error ? (
          <ErrorPanel error={todos.error} onRetry={() => void todos.refetch()} />
        ) : todos.data.length === 0 ? (
          <EmptyState
            icon={<Inbox className="h-5 w-5" />}
            title="Nada por aquí todavía"
            description="Cuando el equipo comparta actividades contigo, aparecerán en esta lista y se actualizarán en tiempo real."
          />
        ) : (
          <div className="space-y-4">
            <PortalTodoList todos={open} empty="No hay actividades en curso." />
            {closed.length > 0 && (
              <details className="group">
                <summary className="cursor-pointer text-xs text-fg-muted">Terminadas ({closed.length})</summary>
                <div className="pt-2">
                  <PortalTodoList todos={closed} />
                </div>
              </details>
            )}
          </div>
        )}
      </section>
      <section className="space-y-3" aria-labelledby="portal-processes">
        <h2 id="portal-processes" className="text-sm font-semibold">
          Procesos compartidos
        </h2>
        {processes.isPending ? (
          <LoadingRows rows={2} />
        ) : processes.error ? (
          <ErrorPanel error={processes.error} onRetry={() => void processes.refetch()} />
        ) : processes.data.length === 0 ? (
          <p className="text-sm text-fg-muted">No hay procesos compartidos contigo.</p>
        ) : (
          <ul className="grid gap-3 sm:grid-cols-2">
            {processes.data.map((p) => (
              <li key={p.id}>
                <Link to="/portal/procesos/$id" params={{ id: p.id }} className="block rounded-lg border border-border bg-elevated p-4 transition-colors hover:border-border-strong">
                  <p className="flex items-center gap-2 font-medium">
                    <Layers className="h-4 w-4 text-fg-subtle" aria-hidden />
                    {p.title}
                  </p>
                  {p.description && <p className="mt-1 line-clamp-2 text-sm text-fg-muted">{p.description}</p>}
                </Link>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  )
}

export function PortalTodoList({ todos, empty }: { todos: PortalTodo[]; empty?: string }) {
  if (todos.length === 0) return empty ? <p className="text-sm text-fg-muted">{empty}</p> : null
  return (
    <ul className="space-y-2" aria-label="Actividades compartidas">
      {todos.map((t) => {
        const st = statusMeta(t.status)
        return (
          <li key={t.id} data-testid="portal-todo" className="rounded-md border border-border bg-elevated px-4 py-3">
            <div className="flex flex-wrap items-center gap-2">
              <span className="font-medium">{t.title}</span>
              <Badge variant={st.variant}>{st.label}</Badge>
            </div>
            <div className="mt-1 flex flex-wrap gap-x-4 text-xs text-fg-muted">
              {t.processTitle && <span>Proceso: {t.processTitle}</span>}
              {t.dueAt && <span title={formatDateTime(t.dueAt)}>Vence {relativeTime(t.dueAt)}</span>}
              {t.completedAt && <span>Completada {formatDateTime(t.completedAt)}</span>}
            </div>
            {t.description && <p className="mt-1.5 whitespace-pre-line text-sm text-fg-muted">{t.description}</p>}
          </li>
        )
      })}
    </ul>
  )
}

export function PortalProcessPage() {
  const { id = "" } = useParams({ strict: false })
  const process = useQuery({ queryKey: ["portal", "process", id], queryFn: () => unwrap(api.GET("/api/processes/{id}", { params: { path: { id } } })) })
  const back = (
    <Button asChild variant="ghost" size="sm" className="-ml-3">
      <Link to="/portal">
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden />
        <span className="font-mono text-[11px] uppercase tracking-wider">Portal</span>
      </Link>
    </Button>
  )
  if (process.isPending) return <div className="space-y-4">{back}<LoadingRows rows={3} /></div>
  if (process.error) return <div className="space-y-4">{back}<ErrorPanel error={process.error} onRetry={() => void process.refetch()} /></div>
  const p = process.data
  return (
    <div className="space-y-6 animate-fade-in">
      {back}
      <PageHeader ribbon="Proceso compartido" title={p.title} description={`Versión ${p.version} · actualizado ${relativeTime(p.updatedAt)}`} />
      <MarkdownView source={p.description} emptyText="Este proceso no tiene descripción." />
      {p.steps.length > 0 && (
        <section className="space-y-3" aria-label="Pasos">
          <h2 className="text-sm font-semibold">Pasos</h2>
          <ol className="space-y-3">
            {p.steps.map((s, i) => (
              <li key={s.id}>
                <Card>
                  <CardHeader className="pb-2">
                    <CardTitle className="flex items-center gap-2 text-base">
                      <span className="font-mono text-xs text-fg-subtle">{String(i + 1).padStart(2, "0")}</span>
                      {s.title}
                      {s.responsibleRole && <Badge variant="outline">{s.responsibleRole}</Badge>}
                    </CardTitle>
                  </CardHeader>
                  <CardContent className="space-y-2">
                    <MarkdownView source={s.description} emptyText="" />
                    {s.doneCriteria && <p className="text-xs text-fg-muted">Terminado cuando: {s.doneCriteria}</p>}
                  </CardContent>
                </Card>
              </li>
            ))}
          </ol>
        </section>
      )}
      {p.attachments.length > 0 && (
        <section className="space-y-2" aria-label="Adjuntos">
          <h2 className="text-sm font-semibold">Adjuntos</h2>
          <ul className="space-y-1">
            {p.attachments.map((a) => (
              <li key={a.fileId}>
                <a href={a.url} className="inline-flex items-center gap-1.5 text-sm text-accent hover:underline">
                  <FileText className="h-3.5 w-3.5" aria-hidden />
                  {a.originalName}
                </a>
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  )
}
