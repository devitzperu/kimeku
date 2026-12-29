import { MutationCache, QueryCache, QueryClient } from "@tanstack/react-query"
import { toast } from "sonner"
import { ApiError } from "./client"

declare module "@tanstack/react-query" {
  interface Register {
    defaultError: Error
    queryMeta: { silentError?: boolean }
    mutationMeta: { silentError?: boolean; successMessage?: string }
  }
}

/** Mensaje uniforme para un error de la API (o de red). */
export function errorMessage(err: unknown): string {
  if (err instanceof ApiError) return err.message
  if (err instanceof TypeError) return "No se pudo conectar con el servidor"
  if (err instanceof Error && err.message) return err.message
  return "Error inesperado"
}

/** Muestra un toast de error, salvo 401 (ya redirige a /login). */
export function notifyError(err: unknown): void {
  if (err instanceof ApiError && err.status === 401) return
  toast.error(errorMessage(err), { id: err instanceof ApiError ? `api-${err.status}-${err.code}` : undefined })
}

export function createQueryClient(): QueryClient {
  return new QueryClient({
    queryCache: new QueryCache({
      onError: (err, query) => {
        if (query.meta?.silentError) return
        // Solo avisamos si no había datos: un refetch en segundo plano fallido no interrumpe.
        if (query.state.data === undefined) notifyError(err)
      },
    }),
    mutationCache: new MutationCache({
      onSuccess: (_data, _vars, _ctx, mutation) => {
        const msg = mutation.meta?.successMessage
        if (msg) toast.success(msg)
      },
      onError: (err, _vars, _ctx, mutation) => {
        if (!mutation.meta?.silentError) notifyError(err)
      },
    }),
    defaultOptions: {
      queries: {
        staleTime: 30_000,
        gcTime: 5 * 60_000,
        refetchOnWindowFocus: true,
        retry: (failureCount, err) => {
          if (err instanceof ApiError && err.status >= 400 && err.status < 500) return false
          return failureCount < 2
        },
      },
      mutations: { retry: false },
    },
  })
}
