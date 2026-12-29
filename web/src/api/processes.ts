import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import type { TreeNode } from "@/components/processes/tree-utils"
import { type ActivityCursor, useActivityFeed } from "./activity"
import { api, type Schemas, unwrap } from "./client"

export type ProcessListItem = Schemas["ProcessListItem"]
export type ProcessDetail = Schemas["ProcessDetail"]
export type ProcessStep = Schemas["ProcessStep"]
export type StepKind = Schemas["StepKind"]
export type CreateProcess = Schemas["CreateProcess"]
export type UpdateProcess = Schemas["UpdateProcess"]

export const processKeys = {
  all: ["processes"] as const,
  list: (q: string) => ["processes", "list", q] as const,
  detail: (id: string) => ["processes", "detail", id] as const,
  versions: (id: string) => ["processes", "versions", id] as const,
  version: (id: string, v: number) => ["processes", "version", id, v] as const,
  diff: (id: string, a: number, b: number) => ["processes", "diff", id, a, b] as const,
  activity: (id: string, includeChildren: boolean) => ["processes", "activity", id, includeChildren] as const,
  binding: (id: string, remote: boolean) => ["processes", "binding", id, remote] as const,
}

export function useProcessList(q = "") {
  return useQuery({
    queryKey: processKeys.list(q),
    queryFn: () => unwrap(api.GET("/api/processes", { params: { query: q ? { q } : {} } })),
    placeholderData: keepPreviousData,
  })
}

/** Construye el árbol a partir de la lista plana (ordenada por `position`). */
export function buildTree(items: ProcessListItem[], tagsById?: Map<string, { id: string; name: string; color: string }>): TreeNode[] {
  const byParent = new Map<string | null, ProcessListItem[]>()
  const ids = new Set(items.map((i) => i.id))
  for (const it of items) {
    // Si el padre no es visible, el proceso se muestra en la raíz.
    const parent = it.parentId && ids.has(it.parentId) ? it.parentId : null
    byParent.set(parent, [...(byParent.get(parent) ?? []), it])
  }
  const build = (parent: string | null): TreeNode[] =>
    (byParent.get(parent) ?? [])
      .toSorted((a, b) => a.position - b.position || a.title.localeCompare(b.title))
      .map((it) => {
        const children = build(it.id)
        return {
          id: it.id,
          title: it.title,
          version: it.version,
          tags: tagsById ? it.tagIds.flatMap((t) => (tagsById.has(t) ? [tagsById.get(t)!] : [])) : undefined,
          children: children.length ? children : undefined,
        }
      })
  return build(null)
}

export function useProcess(id: string) {
  return useQuery({
    queryKey: processKeys.detail(id),
    queryFn: () => unwrap(api.GET("/api/processes/{id}", { params: { path: { id } } })),
  })
}

export function useCreateProcess() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: CreateProcess) => unwrap(api.POST("/api/processes", { body })),
    meta: { successMessage: "Proceso creado" },
    onSuccess: () => qc.invalidateQueries({ queryKey: processKeys.all }),
  })
}

export function useUpdateProcess(id: string) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: UpdateProcess) => unwrap(api.PUT("/api/processes/{id}", { params: { path: { id } }, body })),
    // El 409 (edición concurrente) lo gestiona la página con un aviso propio.
    meta: { silentError: true },
    onSuccess: (data) => {
      qc.setQueryData(processKeys.detail(id), data)
      void qc.invalidateQueries({ queryKey: processKeys.all })
    },
  })
}

export function useDeleteProcess() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/processes/{id}", { params: { path: { id } } })),
    meta: { successMessage: "Proceso eliminado" },
    onSuccess: () => qc.invalidateQueries({ queryKey: processKeys.all }),
  })
}

/** Mover (cambiar de padre y posición) o reordenar hermanos. */
export async function moveProcess(id: string, parentId: string | null, position: number) {
  return unwrap(api.POST("/api/processes/{id}/move", { params: { path: { id } }, body: { parentId, position } }))
}
export async function reorderProcesses(parentId: string | null, orderedIds: string[]) {
  return unwrap(api.POST("/api/processes/reorder", { body: { parentId, orderedIds } }))
}

// ── Versiones ───────────────────────────────────────────────────────────

export function useProcessVersions(id: string) {
  return useQuery({
    queryKey: processKeys.versions(id),
    queryFn: () => unwrap(api.GET("/api/processes/{id}/versions", { params: { path: { id } } })),
  })
}

export function useProcessVersion(id: string, v: number | null) {
  return useQuery({
    queryKey: processKeys.version(id, v ?? -1),
    queryFn: () => unwrap(api.GET("/api/processes/{id}/versions/{v}", { params: { path: { id, v: v! } } })),
    enabled: v !== null,
  })
}

export function useProcessDiff(id: string, a: number | null, b: number | null) {
  return useQuery({
    queryKey: processKeys.diff(id, a ?? -1, b ?? -1),
    queryFn: () => unwrap(api.GET("/api/processes/{id}/versions/{a}/diff/{b}", { params: { path: { id, a: a!, b: b! } } })),
    enabled: a !== null && b !== null && a !== b,
  })
}

export function useRestoreProcessVersion(id: string) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (v: number) => unwrap(api.POST("/api/processes/{id}/versions/{v}/restore", { params: { path: { id, v } } })),
    meta: { successMessage: "Versión restaurada" },
    onSuccess: (data) => {
      qc.setQueryData(processKeys.detail(id), data)
      void qc.invalidateQueries({ queryKey: processKeys.all })
    },
  })
}

// ── Actividad ───────────────────────────────────────────────────────────

export function useProcessActivity(id: string, includeChildren: boolean) {
  return useActivityFeed(processKeys.activity(id, includeChildren), async (cursor: ActivityCursor | undefined) => {
    const data = await unwrap(
      api.GET("/api/processes/{id}/activity", {
        params: { path: { id }, query: { includeChildren, limit: 30, cursor: cursor === undefined ? undefined : Number(cursor) } },
      }),
    )
    return data
  })
}

// ── Repositorio vinculado ───────────────────────────────────────────────

export function useRepoBinding(id: string, remote: boolean) {
  return useQuery({
    queryKey: processKeys.binding(id, remote),
    queryFn: () => unwrap(api.GET("/api/processes/{id}/repo-binding", { params: { path: { id }, query: { remote } } })),
    meta: { silentError: true },
  })
}
