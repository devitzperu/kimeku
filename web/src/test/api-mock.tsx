/** Utilidades de test: `fetch` simulado por ruta y un QueryClient aislado. */
import * as React from "react"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { vi } from "vitest"
import { setCsrfToken } from "@/api/client"

export type Call = { method: string; path: string; search: string; body: unknown }
export type Handler = (req: Request, call: Call) => Response | Promise<Response> | undefined

export function json(status: number, body: unknown): Response {
  return new Response(body === undefined ? null : JSON.stringify(body), {
    status,
    headers: body === undefined ? {} : { "Content-Type": "application/json" },
  })
}

/** Sustituye `fetch`; las peticiones sin manejador responden 404. Devuelve la lista de llamadas. */
export function mockApi(handler: Handler): Call[] {
  const calls: Call[] = []
  setCsrfToken("tok-test")
  vi.stubGlobal(
    "fetch",
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const req = input instanceof Request ? input : new Request(input, init)
      const url = new URL(req.url)
      const text = req.method === "GET" ? "" : await req.clone().text()
      let body: unknown = null
      try {
        body = text ? JSON.parse(text) : null
      } catch {
        body = text
      }
      const call = { method: req.method, path: url.pathname, search: url.search, body }
      calls.push(call)
      return (await handler(req, call)) ?? json(404, { error: { code: "not_found", message: "no encontrado" } })
    }),
  )
  return calls
}

export function withQuery(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity }, mutations: { retry: false } } })
  return <QueryClientProvider client={qc}>{ui}</QueryClientProvider>
}
