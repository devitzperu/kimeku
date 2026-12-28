/**
 * Línea de tiempo de actividad (`activity_log`) de procesos, bitácora, historial y global.
 *
 * Nota: en el OpenAPI, `ActivityPage` colisiona entre módulos: la de procesos/global usa
 * `nextCursor` numérico y la de bitácora/historial, texto. Aquí se acepta cualquiera.
 */
import { useInfiniteQuery } from "@tanstack/react-query"
import type { ActivityItem as TimelineItem } from "@/components/activity/activity-timeline"
import { errorMessage } from "./query"

export type ApiActivity = {
  id: number | string
  action: string
  actorId?: string | null
  actorKind?: string
  actorName?: string | null
  entityType?: string
  entityId?: string
  reason?: string | null
  before?: unknown
  after?: unknown
  createdAt: string
}

export type ActivityCursor = string | number
export type LooseActivityPage = { items: ApiActivity[]; nextCursor?: ActivityCursor | null }

const asRecord = (v: unknown): Record<string, unknown> | null =>
  v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : null

export function toTimelineItem(a: ApiActivity): TimelineItem {
  const actorName = a.actorName ?? (a.actorKind === "api_key" ? "API key" : a.actorKind === "system" ? "Sistema" : null)
  return {
    id: String(a.id),
    action: a.action,
    actor: actorName ? { id: a.actorId ?? undefined, name: actorName } : null,
    createdAt: a.createdAt,
    entityType: a.entityType,
    reason: a.reason ?? null,
    before: asRecord(a.before),
    after: asRecord(a.after),
  }
}

/**
 * Consulta paginada de actividad. `fetchPage(cursor)` llama al endpoint concreto.
 * Devuelve las props listas para `<ActivityTimeline>`.
 */
export function useActivityFeed(
  queryKey: readonly unknown[],
  fetchPage: (cursor: ActivityCursor | undefined) => Promise<LooseActivityPage>,
  enabled = true,
) {
  const q = useInfiniteQuery({
    queryKey,
    queryFn: ({ pageParam }) => fetchPage(pageParam),
    initialPageParam: undefined as ActivityCursor | undefined,
    getNextPageParam: (last) => last.nextCursor ?? undefined,
    enabled,
  })
  const items = q.data?.pages.flatMap((p) => p.items.map(toTimelineItem)) ?? []
  return {
    query: q,
    timeline: {
      items,
      loading: q.isPending && enabled,
      error: q.isError ? errorMessage(q.error) : null,
      hasMore: q.hasNextPage,
      loadingMore: q.isFetchingNextPage,
      onLoadMore: () => void q.fetchNextPage(),
    },
  }
}
