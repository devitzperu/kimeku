import * as React from "react"
import { useInfiniteQuery } from "@tanstack/react-query"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { ActivityTimeline, type ActivityItem } from "@/components/activity/activity-timeline"
import { qk, useUsers } from "@/components/admin/catalog"
import { dayBoundary } from "@/components/admin/format"
import { NativeSelect } from "@/components/admin/native-select"
import { PageHeader } from "@/components/layout/page-header"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"

const ENTITY_TYPES: [string, string][] = [
  ["process", "Procesos"],
  ["bitacora", "Bitácora"],
  ["historial", "Historial"],
  ["flow", "Flujos"],
  ["todo", "Actividades"],
  ["file", "Archivos"],
  ["user", "Usuarios"],
  ["area", "Áreas"],
  ["client", "Clientes"],
  ["tag", "Etiquetas"],
  ["org_node", "Organigrama"],
  ["api_key", "API keys"],
  ["invitation", "Invitaciones"],
]

type Filters = { entityType: string; entityId: string; actorId: string; from: string; to: string }
const EMPTY: Filters = { entityType: "", entityId: "", actorId: "", from: "", to: "" }

/** Entrada de `activity_log` → elemento de la línea de tiempo. */
export function toTimelineItem(a: Schemas["ActivityItem"]): ActivityItem {
  const actorName = a.actorName ?? (a.actorKind === "api_key" ? "API key" : a.actorKind === "system" ? "Sistema" : "Usuario eliminado")
  const title = (a.after?.title ?? a.after?.name ?? a.before?.title ?? a.before?.name) as unknown
  return {
    id: String(a.id),
    action: a.action,
    actor: { id: a.actorId ?? undefined, name: actorName },
    createdAt: a.createdAt,
    entityType: a.entityType,
    entityTitle: typeof title === "string" ? title : a.entityId,
    reason: a.reason,
    before: a.before,
    after: a.after,
  }
}

export function AuditoriaPage() {
  const users = useUsers()
  const [draft, setDraft] = React.useState<Filters>(EMPTY)
  const [filters, setFilters] = React.useState<Filters>(EMPTY)
  const query = useInfiniteQuery({
    queryKey: qk.activity(filters),
    initialPageParam: undefined as number | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/activity", {
          params: {
            query: {
              entityType: filters.entityType || undefined,
              entityId: filters.entityId.trim() || undefined,
              actorId: filters.actorId || undefined,
              from: dayBoundary(filters.from, false),
              to: dayBoundary(filters.to, true),
              limit: 50,
              cursor: pageParam,
            },
          },
        }),
      ),
    getNextPageParam: (last) => last.nextCursor ?? undefined,
  })
  const items = query.data?.pages.flatMap((p) => p.items.map(toTimelineItem)) ?? []
  const set = (patch: Partial<Filters>) => setDraft((d) => ({ ...d, ...patch }))

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader ribbon="I · Configuración" title="Auditoría" description="Todo cambio queda registrado: quién, qué, cuándo y el antes/después." />
      <form
        className="grid gap-2 sm:grid-cols-2 lg:grid-cols-[repeat(5,minmax(0,1fr))_auto_auto]"
        onSubmit={(e) => {
          e.preventDefault()
          setFilters(draft)
        }}
      >
        <NativeSelect aria-label="Tipo de entidad" value={draft.entityType} onChange={(e) => set({ entityType: e.target.value })}>
          <option value="">Todas las entidades</option>
          {ENTITY_TYPES.map(([v, l]) => (
            <option key={v} value={v}>
              {l}
            </option>
          ))}
        </NativeSelect>
        <Input aria-label="Id de la entidad" placeholder="Id de la entidad" value={draft.entityId} onChange={(e) => set({ entityId: e.target.value })} maxLength={64} />
        <NativeSelect aria-label="Persona" value={draft.actorId} onChange={(e) => set({ actorId: e.target.value })}>
          <option value="">Cualquier persona</option>
          {(users.data ?? []).map((u) => (
            <option key={u.id} value={u.id}>
              {u.name}
            </option>
          ))}
        </NativeSelect>
        <Input aria-label="Desde" type="date" value={draft.from} onChange={(e) => set({ from: e.target.value })} />
        <Input aria-label="Hasta" type="date" value={draft.to} onChange={(e) => set({ to: e.target.value })} />
        <Button type="submit">Filtrar</Button>
        <Button
          type="button"
          variant="ghost"
          onClick={() => {
            setDraft(EMPTY)
            setFilters(EMPTY)
          }}
        >
          Limpiar
        </Button>
      </form>
      <ActivityTimeline
        items={items}
        loading={query.isPending}
        error={query.error && !query.data ? errorMessage(query.error) : null}
        hasMore={query.hasNextPage}
        onLoadMore={() => void query.fetchNextPage()}
        loadingMore={query.isFetchingNextPage}
        showEntity
        emptyText="No hay cambios con esos filtros"
      />
    </div>
  )
}
