import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { type ActivityCursor, useActivityFeed } from "./activity"
import { api, type Schemas, unwrap } from "./client"

export type HistorialSummary = Schemas["HistorialSummary"]
export type HistorialDetail = Schemas["HistorialDetail"]
export type HistorialStep = Schemas["HistorialStep"]
export type HistorialFilters = { processId?: string; status?: Schemas["HistorialStatus"]; ownerId?: string }

/** Título que pone el servidor a los pasos de procesos que la persona no puede ver. */
export const HIDDEN_STEP_TITLE = "(sin acceso)"

export const historialKeys = {
  all: ["historial"] as const,
  list: (f: HistorialFilters) => ["historial", "list", f] as const,
  detail: (id: string) => ["historial", "detail", id] as const,
  activity: (id: string) => ["historial", "activity", id] as const,
}

export function useHistorialList(f: HistorialFilters, limit = 30) {
  return useInfiniteQuery({
    queryKey: [...historialKeys.list(f), limit],
    queryFn: ({ pageParam }) => unwrap(api.GET("/api/historial", { params: { query: { ...f, limit, cursor: pageParam } } })),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.nextCursor ?? undefined,
  })
}

export function useHistorial(id: string) {
  return useQuery({ queryKey: historialKeys.detail(id), queryFn: () => unwrap(api.GET("/api/historial/{id}", { params: { path: { id } } })) })
}

export function useCreateHistorial() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: Schemas["CreateHistorial"]) => unwrap(api.POST("/api/historial", { body })),
    meta: { successMessage: "Ejecución iniciada" },
    onSuccess: () => qc.invalidateQueries({ queryKey: historialKeys.all }),
  })
}

export type StepOp = "start" | "finish" | "skip"
export type HistorialOp = "start" | "finish" | "cancel"

/** Transiciones de la ejecución y de sus pasos. Todas devuelven el detalle actualizado. */
export function useHistorialActions(id: string) {
  const qc = useQueryClient()
  const onSuccess = (data: HistorialDetail) => {
    qc.setQueryData(historialKeys.detail(id), data)
    void qc.invalidateQueries({ queryKey: historialKeys.activity(id) })
    void qc.invalidateQueries({ queryKey: ["historial", "list"] })
  }
  const step = useMutation({
    mutationFn: ({ stepId, op, notes }: { stepId: string; op: StepOp; notes?: string }) => {
      const body = { notes: notes?.trim() || null }
      const params = { path: { step_id: stepId } }
      if (op === "start") return unwrap(api.POST("/api/historial/steps/{step_id}/start", { params, body }))
      if (op === "finish") return unwrap(api.POST("/api/historial/steps/{step_id}/finish", { params, body }))
      return unwrap(api.POST("/api/historial/steps/{step_id}/skip", { params, body }))
    },
    onSuccess,
  })
  const run = useMutation({
    mutationFn: (op: HistorialOp) => {
      const params = { path: { id } }
      if (op === "start") return unwrap(api.POST("/api/historial/{id}/start", { params }))
      if (op === "finish") return unwrap(api.POST("/api/historial/{id}/finish", { params }))
      return unwrap(api.POST("/api/historial/{id}/cancel", { params }))
    },
    onSuccess,
  })
  const comment = useMutation({
    mutationFn: ({ stepId, content }: { stepId: string; content: string }) =>
      unwrap(api.POST("/api/historial/steps/{step_id}/comments", { params: { path: { step_id: stepId } }, body: { content } })),
    onSuccess: () => qc.invalidateQueries({ queryKey: historialKeys.detail(id) }),
  })
  const attach = useMutation({
    mutationFn: ({ stepId, fileIds }: { stepId: string; fileIds: string[] }) =>
      unwrap(api.POST("/api/historial/steps/{step_id}/attachments", { params: { path: { step_id: stepId } }, body: { fileIds } })),
    meta: { successMessage: "Adjuntos añadidos" },
    onSuccess: () => qc.invalidateQueries({ queryKey: historialKeys.detail(id) }),
  })
  const remove = useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/historial/{id}", { params: { path: { id } } })),
    meta: { successMessage: "Ejecución eliminada" },
    onSuccess: () => qc.invalidateQueries({ queryKey: ["historial", "list"] }),
  })
  return { step, run, comment, attach, remove }
}

export function useHistorialActivity(id: string) {
  return useActivityFeed(historialKeys.activity(id), async (cursor: ActivityCursor | undefined) => {
    const data = await unwrap(
      api.GET("/api/historial/{id}/activity", { params: { path: { id }, query: { limit: 30, cursor: cursor === undefined ? undefined : String(cursor) } } }),
    )
    return data
  })
}
