import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { api, type Schemas, unwrap } from "./client"

export type FlowSummary = Schemas["FlowSummary"]
export type FlowDetail = Schemas["FlowDetail"]
export type ExecutionSummary = Schemas["ExecutionSummary"]
export type ExecutionDetail = Schemas["ExecutionDetail"]
export type NodeExecution = Schemas["NodeExecution"]
export type FlowDiff = Schemas["FlowDiff"]
export type ExecutionListItem = Schemas["ExecutionListItem"]
export type CronPreview = Schemas["CronPreview"]
export type CronSchedule = Schemas["CronSchedule"]

/** Filtros de la lista global de ejecuciones. */
export type ExecutionFilters = { status?: string; flowId?: string; processId?: string }

/**
 * Versiones de un flow. En el OpenAPI, `VersionSummary`/`VersionDetail` colisionan con los de
 * procesos (mismo nombre de esquema), así que aquí se declaran con la forma real del servidor.
 */
export type FlowVersionSummary = { version: number; name: string; note?: string | null; editedBy?: string | null; createdAt: string; current: boolean }
export type FlowVersionDetail = FlowVersionSummary & { nodes: unknown[]; edges: unknown[]; triggers: unknown[] }

export const flowKeys = {
  all: ["flows"] as const,
  list: (processId?: string) => ["flows", "list", processId ?? null] as const,
  detail: (id: string) => ["flows", "detail", id] as const,
  versions: (id: string) => ["flows", "versions", id] as const,
  version: (id: string, v: number) => ["flows", "version", id, v] as const,
  diff: (id: string, from: number, to: number) => ["flows", "diff", id, from, to] as const,
  executions: (id: string, status?: string) => ["flows", "executions", id, status ?? null] as const,
  execution: (id: string) => ["flows", "execution", id] as const,
  allExecutions: (f: ExecutionFilters) => ["flows", "all-executions", f.status ?? null, f.flowId ?? null, f.processId ?? null] as const,
  cronPreview: (expression: string, timezone: string) => ["flows", "cron-preview", expression, timezone] as const,
}

export function useFlowList(processId?: string) {
  return useInfiniteQuery({
    queryKey: flowKeys.list(processId),
    queryFn: ({ pageParam }) => unwrap(api.GET("/api/flows", { params: { query: { processId, limit: 50, cursor: pageParam } } })),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.nextCursor ?? undefined,
  })
}

export function useFlow(id: string | undefined) {
  return useQuery({
    queryKey: flowKeys.detail(id ?? ""),
    queryFn: () => unwrap(api.GET("/api/flows/{id}", { params: { path: { id: id! } } })),
    enabled: Boolean(id),
  })
}

export function useFlowVersions(id: string) {
  return useQuery({
    queryKey: flowKeys.versions(id),
    queryFn: async () => (await unwrap(api.GET("/api/flows/{id}/versions", { params: { path: { id } } }))) as unknown as FlowVersionSummary[],
  })
}

export function useFlowVersion(id: string, v: number | null) {
  return useQuery({
    queryKey: flowKeys.version(id, v ?? -1),
    queryFn: async () =>
      (await unwrap(api.GET("/api/flows/{id}/versions/{version}", { params: { path: { id, version: v! } } }))) as unknown as FlowVersionDetail,
    enabled: v !== null,
  })
}

export function useFlowDiff(id: string, from: number | null, to: number | null) {
  return useQuery({
    queryKey: flowKeys.diff(id, from ?? -1, to ?? -1),
    queryFn: () => unwrap(api.GET("/api/flows/{id}/diff", { params: { path: { id }, query: { from: from!, to: to! } } })),
    enabled: from !== null && to !== null && from !== to,
  })
}

export function useFlowExecutions(id: string, status?: string) {
  return useInfiniteQuery({
    queryKey: flowKeys.executions(id, status),
    queryFn: ({ pageParam }) => unwrap(api.GET("/api/flows/{id}/executions", { params: { path: { id }, query: { status, limit: 30, cursor: pageParam } } })),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.nextCursor ?? undefined,
  })
}

export const ACTIVE_EXEC = new Set(["PENDING", "RUNNING", "WAITING_INPUT"])

/** Intervalo de refresco de la lista global mientras haya ejecuciones en curso. */
export const EXECUTIONS_REFRESH_MS = 5000

/** Ejecuciones de todos los flows visibles (`GET /api/flow-executions`), más recientes primero. */
export function useAllExecutions(filters: ExecutionFilters) {
  return useInfiniteQuery({
    queryKey: flowKeys.allExecutions(filters),
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/flow-executions", {
          params: { query: { status: filters.status, flowId: filters.flowId, processId: filters.processId, limit: 50, cursor: pageParam } },
        }),
      ),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.nextCursor ?? undefined,
    // Mientras alguna siga en curso, se refresca sola.
    refetchInterval: (q) =>
      q.state.data?.pages.some((p) => p.items.some((e) => ACTIVE_EXEC.has(e.status))) ? EXECUTIONS_REFRESH_MS : false,
  })
}

/**
 * Próximas 3 ejecuciones de una expresión cron (`POST /api/flows/cron-preview`), calculadas
 * en el servidor. Con `expression` vacía no consulta.
 */
export function useCronPreview(expression: string, timezone: string) {
  const expr = expression.trim().replace(/\s+/g, " ")
  return useQuery({
    queryKey: flowKeys.cronPreview(expr, timezone),
    queryFn: () => unwrap(api.POST("/api/flows/cron-preview", { body: { expression: expr, timezone } })),
    enabled: expr.length > 0,
    retry: false,
    staleTime: 30_000,
    meta: { silentError: true },
  })
}

export function useExecution(id: string) {
  return useQuery({
    queryKey: flowKeys.execution(id),
    queryFn: () => unwrap(api.GET("/api/flow-executions/{id}", { params: { path: { id } } })),
    // Mientras la ejecución avanza, se refresca cada pocos segundos.
    refetchInterval: (q) => (q.state.data && ACTIVE_EXEC.has(q.state.data.status) ? 3000 : false),
  })
}

/** Acciones sobre un flow (activar, ejecutar, token de webhook, restaurar, borrar). */
export function useFlowActions(id: string) {
  const qc = useQueryClient()
  const setDetail = (d: FlowDetail) => {
    qc.setQueryData(flowKeys.detail(id), d)
    void qc.invalidateQueries({ queryKey: ["flows", "list"] })
  }
  return {
    activate: useMutation({
      mutationFn: (on: boolean) =>
        on
          ? unwrap(api.POST("/api/flows/{id}/activate", { params: { path: { id } } }))
          : unwrap(api.POST("/api/flows/{id}/deactivate", { params: { path: { id } } })),
      onSuccess: setDetail,
    }),
    run: useMutation({
      mutationFn: (input: unknown) => unwrap(api.POST("/api/flows/{id}/run", { params: { path: { id } }, body: { input } })),
      onSuccess: () => qc.invalidateQueries({ queryKey: ["flows", "executions", id] }),
    }),
    createToken: useMutation({
      mutationFn: () => unwrap(api.POST("/api/flows/{id}/webhook-token", { params: { path: { id } } })),
      onSuccess: () => qc.invalidateQueries({ queryKey: flowKeys.detail(id) }),
    }),
    revokeToken: useMutation({
      mutationFn: () => unwrap(api.DELETE("/api/flows/{id}/webhook-token", { params: { path: { id } } })),
      meta: { successMessage: "Token revocado" },
      onSuccess: () => qc.invalidateQueries({ queryKey: flowKeys.detail(id) }),
    }),
    restore: useMutation({
      mutationFn: ({ version, note }: { version: number; note?: string }) =>
        unwrap(api.POST("/api/flows/{id}/versions/{version}/restore", { params: { path: { id, version } }, body: { note: note || null } })),
      meta: { successMessage: "Versión restaurada" },
      onSuccess: (d) => {
        setDetail(d)
        void qc.invalidateQueries({ queryKey: flowKeys.versions(id) })
      },
    }),
    remove: useMutation({
      mutationFn: () => unwrap(api.DELETE("/api/flows/{id}", { params: { path: { id } } })),
      meta: { successMessage: "Flujo eliminado" },
      onSuccess: () => qc.invalidateQueries({ queryKey: flowKeys.all }),
    }),
  }
}

export function useExecutionActions(id: string) {
  const qc = useQueryClient()
  const refresh = () => qc.invalidateQueries({ queryKey: flowKeys.execution(id) })
  return {
    cancel: useMutation({
      mutationFn: () => unwrap(api.POST("/api/flow-executions/{id}/cancel", { params: { path: { id } } })),
      meta: { successMessage: "Ejecución cancelada" },
      onSuccess: refresh,
    }),
    complete: useMutation({
      mutationFn: ({ nodeId, comment, output }: { nodeId: string; comment?: string; output?: unknown }) =>
        unwrap(
          api.POST("/api/flow-executions/{id}/nodes/{node_id}/complete", {
            params: { path: { id, node_id: nodeId } },
            body: { comment: comment?.trim() || null, output },
          }),
        ),
      meta: { successMessage: "Tarea completada" },
      onSuccess: refresh,
    }),
  }
}
