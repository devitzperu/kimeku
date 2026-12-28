/**
 * Consultas compartidas de catálogos (etiquetas, áreas, clientes, usuarios, procesos) y sesión.
 * Todas usan el cliente tipado contra la API real.
 */
import { useQuery } from "@tanstack/react-query"
import { useMe } from "@/api/auth"
import { api, type Schemas, unwrap } from "@/api/client"

export type Role = "ADMIN" | "EDITOR" | "VIEWER" | "CLIENT"
export type Session = Schemas["MeResponse"] & { role: Role }

export const ROLE_LABEL: Record<Role, string> = {
  ADMIN: "Administrador",
  EDITOR: "Editor",
  VIEWER: "Lector",
  CLIENT: "Cliente",
}

export const qk = {
  tags: ["tags"] as const,
  areas: ["areas"] as const,
  areaMembers: (id: string) => ["areas", id, "members"] as const,
  clients: ["clients"] as const,
  client: (id: string) => ["clients", id] as const,
  clientUsers: (id: string) => ["clients", id, "users"] as const,
  users: ["users"] as const,
  processes: ["processes", "list"] as const,
  orgNodes: ["org-nodes"] as const,
  invitations: ["invitations"] as const,
  apiKeys: (all: boolean) => ["api-keys", { all }] as const,
  integrations: ["integrations"] as const,
  activity: (f: object) => ["activity", f] as const,
  todos: ["todos"] as const,
  todo: (id: string) => ["todos", "item", id] as const,
  todoEvents: (id: string) => ["todos", "item", id, "events"] as const,
}

/** Sesión actual (ya cargada por el router antes de mostrar la página). */
export function useSession(): Session | null {
  const { data } = useMe()
  return (data as Session | null | undefined) ?? null
}

export function useTags() {
  return useQuery({ queryKey: qk.tags, queryFn: () => unwrap(api.GET("/api/tags")).then((r) => r.items), staleTime: 60_000 })
}

export function useAreas() {
  return useQuery({ queryKey: qk.areas, queryFn: () => unwrap(api.GET("/api/areas")).then((r) => r.items), staleTime: 60_000 })
}

export function useClients(enabled = true) {
  return useQuery({
    queryKey: qk.clients,
    queryFn: () => unwrap(api.GET("/api/clients")).then((r) => r.items),
    staleTime: 60_000,
    enabled,
  })
}

/** Todos los usuarios de la organización (recorre las páginas; máximo 2000). */
export async function fetchAllUsers(): Promise<Schemas["UserView"][]> {
  const out: Schemas["UserView"][] = []
  let cursor: string | undefined
  for (let i = 0; i < 10; i++) {
    const page = await unwrap(api.GET("/api/users", { params: { query: { limit: 200, cursor } } }))
    out.push(...page.items)
    if (!page.nextCursor) break
    cursor = page.nextCursor
  }
  return out
}

export function useUsers(enabled = true) {
  return useQuery({ queryKey: qk.users, queryFn: fetchAllUsers, staleTime: 60_000, enabled })
}

export function useProcesses(enabled = true) {
  return useQuery({
    queryKey: qk.processes,
    queryFn: () => unwrap(api.GET("/api/processes")).then((r) => r.items),
    staleTime: 60_000,
    enabled,
  })
}
