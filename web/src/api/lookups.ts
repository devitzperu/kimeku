/**
 * Catálogos de solo lectura que usan los formularios de trabajo (selectores de áreas,
 * clientes, etiquetas y personas). Todos los roles internos pueden leerlos.
 */
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useMe } from "./auth"
import { api, type Role, type Schemas, unwrap } from "./client"

export const lookupKeys = {
  tags: ["lookups", "tags"] as const,
  areas: ["lookups", "areas"] as const,
  clients: ["lookups", "clients"] as const,
  users: ["lookups", "users"] as const,
}

const LOOKUP_STALE = 5 * 60_000

export function useTags() {
  return useQuery({
    queryKey: lookupKeys.tags,
    queryFn: async () => (await unwrap(api.GET("/api/tags"))).items,
    staleTime: LOOKUP_STALE,
  })
}

export function useAreas() {
  return useQuery({
    queryKey: lookupKeys.areas,
    queryFn: async () => (await unwrap(api.GET("/api/areas"))).items,
    staleTime: LOOKUP_STALE,
  })
}

export function useClients() {
  return useQuery({
    queryKey: lookupKeys.clients,
    queryFn: async () => (await unwrap(api.GET("/api/clients"))).items,
    staleTime: LOOKUP_STALE,
  })
}

/** Personas de la organización (primera página de 200; suficiente para los selectores). */
export function useUsers() {
  return useQuery({
    queryKey: lookupKeys.users,
    queryFn: async () => (await unwrap(api.GET("/api/users", { params: { query: { limit: 200 } } }))).items,
    staleTime: LOOKUP_STALE,
  })
}

export function useCreateTag() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (body: Schemas["TagInput"]) => unwrap(api.POST("/api/tags", { body })),
    onSuccess: () => qc.invalidateQueries({ queryKey: lookupKeys.tags }),
  })
}

/** Rol de la sesión y permisos derivados para las páginas de trabajo. */
export function useRole(): { role: Role | undefined; canWrite: boolean; isAdmin: boolean; userId: string | undefined } {
  const me = useMe().data
  const role = me?.role
  return { role, canWrite: role === "ADMIN" || role === "EDITOR", isAdmin: role === "ADMIN", userId: me?.id }
}
