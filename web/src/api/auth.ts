import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { api, ApiError, type Me, type Role, type Schemas, setCsrfToken, unwrap } from "./client"

export const meQueryKey = ["auth", "me"] as const

/** Sesión actual o `null` si no hay sesión (401). */
export async function fetchMe(): Promise<Me | null> {
  try {
    const me = toMe(await unwrap(api.GET("/api/auth/me")))
    setCsrfToken(me.csrfToken ?? null)
    return me
  } catch (err) {
    if (err instanceof ApiError && err.status === 401) return null
    throw err
  }
}

/** Normaliza la respuesta de sesión (`MeResponse.role` llega como texto). */
export function toMe(raw: Schemas["MeResponse"]): Me {
  return { ...raw, role: raw.role as Role }
}

export function useMe() {
  return useQuery({ queryKey: meQueryKey, queryFn: fetchMe, staleTime: 5 * 60_000, retry: false })
}

/** Ruta de inicio según el rol: CLIENT va al portal. */
export function homeForRole(role: Role): string {
  return role === "CLIENT" ? "/portal" : "/"
}

export function useLogin() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: async (body: { email: string; password: string }) => toMe(await unwrap(api.POST("/api/auth/login", { body }))),
    meta: { silentError: true },
    onSuccess: (me) => {
      setCsrfToken(me.csrfToken ?? null)
      qc.setQueryData(meQueryKey, me)
    },
  })
}

export function useLogout() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: async () => {
      await api.POST("/api/auth/logout")
    },
    onSettled: () => {
      setCsrfToken(null)
      qc.clear()
      qc.setQueryData(meQueryKey, null)
    },
  })
}
