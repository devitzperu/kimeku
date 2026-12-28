import { useQuery } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import { BookOpen, Clock, FileText, ListTodo, type LucideIcon } from "lucide-react"
import { type ActivityCursor, useActivityFeed } from "@/api/activity"
import { useBitacoraList } from "@/api/bitacora"
import { api, unwrap } from "@/api/client"
import { useHistorialList } from "@/api/historial"
import { useRole } from "@/api/lookups"
import { useProcessList } from "@/api/processes"
import { ActivityTimeline } from "@/components/activity/activity-timeline"
import { PageHeader } from "@/components/layout/page-header"
import { EmptyLine, ErrorBlock, fromNow, LoadingBlock, Section, StatusBadge } from "@/components/work/common"
import { Skeleton } from "@/components/ui/skeleton"
import { SECTIONS } from "@/pages/sections"
import { Progress } from "./historial-list"

/** Cuenta mis actividades de un estado (primera página de 200; "200+" si hay más). */
function useTodoCount(status: string) {
  return useQuery({
    queryKey: ["todos", "count", status],
    queryFn: async () => {
      const page = await unwrap(api.GET("/api/todos", { params: { query: { status, limit: 200 } } }))
      return { count: page.items.length, more: Boolean(page.nextCursor) }
    },
  })
}

export function InicioPage() {
  const def = SECTIONS.inicio
  const { isAdmin } = useRole()
  const pending = useTodoCount("PENDING")
  const inProgress = useTodoCount("IN_PROGRESS")
  const processes = useProcessList()
  const running = useHistorialList({ status: "IN_PROGRESS" }, 5)
  const bitacora = useBitacoraList({}, 5)
  const recent = (processes.data?.items ?? []).toSorted((a, b) => b.updatedAt.localeCompare(a.updatedAt)).slice(0, 6)
  const runningItems = running.data?.pages[0]?.items ?? []
  const bitacoraItems = bitacora.data?.pages[0]?.items ?? []

  return (
    <div className="space-y-8 animate-fade-in">
      <PageHeader ribbon={def.ribbon} title={def.title} description={def.description} />

      <div className="grid gap-3 sm:grid-cols-2 lg:grid-cols-4">
        <Stat icon={ListTodo} label="Mis actividades pendientes" query={pending} to="/todos" />
        <Stat icon={ListTodo} label="Mis actividades en curso" query={inProgress} to="/todos" />
        <Stat
          icon={Clock}
          label="Ejecuciones en curso"
          query={{ isPending: running.isPending, isError: running.isError, data: { count: runningItems.length, more: running.hasNextPage } }}
          to="/historial"
        />
        <Stat
          icon={FileText}
          label="Procesos documentados"
          query={{ isPending: processes.isPending, isError: processes.isError, data: { count: processes.data?.items.length ?? 0, more: Boolean(processes.data?.truncated) } }}
          to="/procesos"
        />
      </div>

      <div className="grid gap-8 lg:grid-cols-2">
        <Section title="Procesos actualizados recientemente">
          {processes.isPending ? (
            <LoadingBlock rows={4} />
          ) : processes.isError ? (
            <ErrorBlock error={processes.error} onRetry={() => void processes.refetch()} />
          ) : recent.length === 0 ? (
            <EmptyLine>Aún no hay procesos. Empieza documentando el primero.</EmptyLine>
          ) : (
            <ul className="divide-y divide-border rounded-lg border border-border bg-elevated">
              {recent.map((p) => (
                <li key={p.id}>
                  <Link to="/procesos/$id" params={{ id: p.id }} className="flex items-center gap-3 px-4 py-2.5 hover:bg-subtle">
                    <FileText className="h-4 w-4 text-fg-subtle" aria-hidden />
                    <span className="flex-1 truncate text-sm">{p.title}</span>
                    <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
                      v{p.version} · {fromNow(p.updatedAt)}
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </Section>

        <Section title="Ejecuciones en curso">
          {running.isPending ? (
            <LoadingBlock rows={3} />
          ) : running.isError ? (
            <ErrorBlock error={running.error} />
          ) : runningItems.length === 0 ? (
            <EmptyLine>No hay ejecuciones en curso.</EmptyLine>
          ) : (
            <ul className="divide-y divide-border rounded-lg border border-border bg-elevated">
              {runningItems.map((h) => (
                <li key={h.id}>
                  <Link to="/historial/$id" params={{ id: h.id }} className="flex items-center gap-3 px-4 py-2.5 hover:bg-subtle">
                    <span className="min-w-0 flex-1">
                      <span className="block truncate text-sm">{h.title}</span>
                      <span className="block truncate text-xs text-fg-subtle">
                        {h.processTitle} · {h.ownerName ?? "—"}
                      </span>
                    </span>
                    <Progress done={h.stepsDone} total={h.stepsTotal} />
                    <StatusBadge status={h.status} />
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </Section>

        <Section title="Bitácora reciente">
          {bitacora.isPending ? (
            <LoadingBlock rows={3} />
          ) : bitacora.isError ? (
            <ErrorBlock error={bitacora.error} />
          ) : bitacoraItems.length === 0 ? (
            <EmptyLine>Sin entradas en la bitácora.</EmptyLine>
          ) : (
            <ul className="divide-y divide-border rounded-lg border border-border bg-elevated">
              {bitacoraItems.map((b) => (
                <li key={b.id}>
                  <Link to="/bitacora/$id" params={{ id: b.id }} className="flex items-center gap-3 px-4 py-2.5 hover:bg-subtle">
                    <BookOpen className="h-4 w-4 text-fg-subtle" aria-hidden />
                    <span className="flex-1 truncate text-sm">{b.title}</span>
                    <span className="text-xs text-fg-subtle">
                      {b.authorName ?? "—"} · {fromNow(b.updatedAt)}
                    </span>
                  </Link>
                </li>
              ))}
            </ul>
          )}
        </Section>

        {isAdmin && <OrgActivity />}
      </div>
    </div>
  )
}

/** Actividad de toda la organización (solo ADMIN puede leer `/api/activity`). */
function OrgActivity() {
  const { timeline } = useActivityFeed(["activity", "global"], async (cursor: ActivityCursor | undefined) => {
    const data = await unwrap(api.GET("/api/activity", { params: { query: { limit: 15, cursor: cursor === undefined ? undefined : Number(cursor) } } }))
    return data
  })
  return (
    <Section title="Actividad reciente de la organización">
      <ActivityTimeline {...timeline} showEntity />
    </Section>
  )
}

function Stat({
  icon: Icon,
  label,
  query,
  to,
}: {
  icon: LucideIcon
  label: string
  query: { isPending: boolean; isError: boolean; data?: { count: number; more: boolean } }
  to: "/todos" | "/historial" | "/procesos"
}) {
  return (
    <Link to={to} className="group rounded-lg border border-border bg-elevated p-4 transition-colors hover:border-accent-border">
      <div className="flex items-center gap-2 text-fg-muted">
        <Icon className="h-4 w-4" aria-hidden />
        <span className="text-xs">{label}</span>
      </div>
      <div className="mt-2 text-3xl font-semibold tracking-tight">
        {query.isPending ? <Skeleton className="h-8 w-12" /> : query.isError ? "—" : `${query.data?.count ?? 0}${query.data?.more ? "+" : ""}`}
      </div>
    </Link>
  )
}
