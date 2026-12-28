import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { type ActivityCursor, useActivityFeed } from "./activity"
import { api, type Schemas, unwrap } from "./client"

export type BitacoraSummary = Schemas["BitacoraSummary"]
export type BitacoraDetail = Schemas["BitacoraDetail"]
export type BitacoraFilters = { processId?: string; authorId?: string }

/** Instantánea guardada de una versión (el OpenAPI la declara sin tipo). */
export type BitacoraSnapshot = {
  title?: string
  description?: string | null
  version?: number
  authorId?: string | null
  processIds?: string[]
  attachments?: { fileId: string; originalName: string; mimeType: string; sizeBytes: number }[]
}

export const bitacoraKeys = {
  all: ["bitacora"] as const,
  list: (f: BitacoraFilters) => ["bitacora", "list", f] as const,
  detail: (id: string) => ["bitacora", "detail", id] as const,
  versions: (id: string) => ["bitacora", "versions", id] as const,
  version: (id: string, v: number) => ["bitacora", "version", id, v] as const,
  activity: (id: string) => ["bitacora", "activity", id] as const,
}

export function useBitacoraList(f: BitacoraFilters, limit = 30) {
  return useInfiniteQuery({
    queryKey: [...bitacoraKeys.list(f), limit],
    queryFn: ({ pageParam }) => unwrap(api.GET("/api/bitacora", { params: { query: { ...f, limit, cursor: pageParam } } })),
    initialPageParam: undefined as string | undefined,
    getNextPageParam: (last) => last.nextCursor ?? undefined,
  })
}

export function useBitacora(id: string | undefined) {
  return useQuery({
    queryKey: bitacoraKeys.detail(id ?? ""),
    queryFn: () => unwrap(api.GET("/api/bitacora/{id}", { params: { path: { id: id! } } })),
    enabled: Boolean(id),
  })
}

export function useCreateBitacora() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: Schemas["CreateBitacora"]) => unwrap(api.POST("/api/bitacora", { body })),
    meta: { successMessage: "Entrada creada" },
    onSuccess: () => qc.invalidateQueries({ queryKey: bitacoraKeys.all }),
  })
}

export function useUpdateBitacora(id: string) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: Schemas["UpdateBitacora"]) => unwrap(api.PATCH("/api/bitacora/{id}", { params: { path: { id } }, body })),
    meta: { successMessage: "Cambios guardados" },
    onSuccess: (d) => {
      qc.setQueryData(bitacoraKeys.detail(id), d)
      void qc.invalidateQueries({ queryKey: ["bitacora", "list"] })
      void qc.invalidateQueries({ queryKey: bitacoraKeys.versions(id) })
      void qc.invalidateQueries({ queryKey: bitacoraKeys.activity(id) })
    },
  })
}

export function useDeleteBitacora() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/bitacora/{id}", { params: { path: { id } } })),
    meta: { successMessage: "Entrada eliminada" },
    onSuccess: () => qc.invalidateQueries({ queryKey: bitacoraKeys.all }),
  })
}

export function useBitacoraVersions(id: string) {
  return useQuery({ queryKey: bitacoraKeys.versions(id), queryFn: () => unwrap(api.GET("/api/bitacora/{id}/versions", { params: { path: { id } } })) })
}

export async function fetchBitacoraVersion(id: string, version: number) {
  const v = await unwrap(api.GET("/api/bitacora/{id}/versions/{version}", { params: { path: { id, version } } }))
  return { ...v, data: (v.data ?? {}) as BitacoraSnapshot }
}

export function useBitacoraVersion(id: string, v: number | null) {
  return useQuery({ queryKey: bitacoraKeys.version(id, v ?? -1), queryFn: () => fetchBitacoraVersion(id, v!), enabled: v !== null })
}

export function useBitacoraActivity(id: string) {
  return useActivityFeed(bitacoraKeys.activity(id), async (cursor: ActivityCursor | undefined) => {
    const data = await unwrap(
      api.GET("/api/bitacora/{id}/activity", { params: { path: { id }, query: { limit: 30, cursor: cursor === undefined ? undefined : String(cursor) } } }),
    )
    return data
  })
}
