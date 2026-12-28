import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { type ActivityCursor, useActivityFeed } from "./activity"
import { api, type Schemas, unwrap } from "./client"

export type BitacoraSummary = Schemas["BitacoraSummary"]
export type BitacoraDetail = Schemas["BitacoraDetail"]
export type BitacoraFilters = { processId?: string; authorId?: string }

/** Instantánea guardada de una versión. */
export type BitacoraSnapshot = Schemas["BitacoraSnapshot"]
/** Versión en las rutas de diff: un número o la vigente. */
export type BitacoraVersionRef = number | "current"

export const bitacoraKeys = {
  all: ["bitacora"] as const,
  list: (f: BitacoraFilters) => ["bitacora", "list", f] as const,
  detail: (id: string) => ["bitacora", "detail", id] as const,
  versions: (id: string) => ["bitacora", "versions", id] as const,
  version: (id: string, v: number) => ["bitacora", "version", id, v] as const,
  diff: (id: string, a: BitacoraVersionRef, b: BitacoraVersionRef) => ["bitacora", "diff", id, a, b] as const,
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

export function fetchBitacoraVersion(id: string, version: number) {
  return unwrap(api.GET("/api/bitacora/{id}/versions/{version}", { params: { path: { id, version } } }))
}

export function useBitacoraVersion(id: string, v: number | null) {
  return useQuery({ queryKey: bitacoraKeys.version(id, v ?? -1), queryFn: () => fetchBitacoraVersion(id, v!), enabled: v !== null })
}

/** Diferencias calculadas por el servidor (diff por campo y por líneas en los textos). */
export function useBitacoraDiff(id: string, a: BitacoraVersionRef | null, b: BitacoraVersionRef | null) {
  return useQuery({
    queryKey: bitacoraKeys.diff(id, a ?? -1, b ?? -1),
    queryFn: () => unwrap(api.GET("/api/bitacora/{id}/versions/{a}/diff/{b}", { params: { path: { id, a: String(a), b: String(b) } } })),
    enabled: a !== null && b !== null && a !== b,
  })
}

/** Restaura una versión anterior como versión nueva (avisa de los procesos que no se volvieron a vincular). */
export function useRestoreBitacoraVersion(id: string) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (version: number) => unwrap(api.POST("/api/bitacora/{id}/versions/{version}/restore", { params: { path: { id, version } } })),
    onSuccess: (r) => {
      qc.setQueryData(bitacoraKeys.detail(id), r.bitacora)
      if (r.skippedProcessIds.length > 0) {
        const n = r.skippedProcessIds.length
        toast.warning(`Versión ${r.restoredFrom} restaurada`, {
          description: `${n} ${n === 1 ? "proceso vinculado no se restauró" : "procesos vinculados no se restauraron"}: ya no existen o no tienes acceso.`,
        })
      } else {
        toast.success(`Versión ${r.restoredFrom} restaurada`)
      }
      void qc.invalidateQueries({ queryKey: ["bitacora", "list"] })
      void qc.invalidateQueries({ queryKey: bitacoraKeys.versions(id) })
      void qc.invalidateQueries({ queryKey: ["bitacora", "diff", id] })
      void qc.invalidateQueries({ queryKey: bitacoraKeys.activity(id) })
    },
  })
}

export function useBitacoraActivity(id: string) {
  return useActivityFeed(bitacoraKeys.activity(id), async (cursor: ActivityCursor | undefined) => {
    const data = await unwrap(
      api.GET("/api/bitacora/{id}/activity", { params: { path: { id }, query: { limit: 30, cursor: cursor === undefined ? undefined : String(cursor) } } }),
    )
    return data
  })
}
