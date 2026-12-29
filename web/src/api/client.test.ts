import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { api, ApiError, apiFetch, getCsrfToken, setCsrfToken, setUnauthorizedHandler, toApiError, unwrap } from "./client"

type Call = { url: string; method: string; csrf: string | null; body: string | null }

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } })
}

const ME = { id: "u1", email: "a@b.c", name: "Ana", role: "EDITOR", clientId: null, csrfToken: "tok-1" }

describe("cliente API", () => {
  let calls: Call[]
  let handler: (req: Request) => Response | Promise<Response>

  beforeEach(() => {
    calls = []
    setCsrfToken(null)
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const req = input instanceof Request ? input : new Request(input, init)
        const body = req.method === "GET" || req.method === "HEAD" ? null : await req.clone().text()
        calls.push({ url: new URL(req.url).pathname, method: req.method, csrf: req.headers.get("X-CSRF-Token"), body })
        return handler(req)
      }),
    )
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    setUnauthorizedHandler(null)
  })

  it("envía X-CSRF-Token en peticiones que modifican datos y no en GET", async () => {
    setCsrfToken("tok-1")
    handler = () => json(200, { results: [] })
    await api.GET("/api/search", { params: { query: { q: "ab" } } })
    handler = () => new Response(null, { status: 204 })
    await api.POST("/api/auth/logout")
    expect(calls[0]).toMatchObject({ method: "GET", csrf: null })
    expect(calls[1]).toMatchObject({ method: "POST", csrf: "tok-1" })
    // Tras cerrar sesión, el token se olvida.
    expect(getCsrfToken()).toBeNull()
  })

  it("pide el token a /api/auth/me si aún no lo tiene", async () => {
    handler = (req) => (new URL(req.url).pathname === "/api/auth/me" ? json(200, ME) : json(201, { id: "f1", originalName: "a.txt", mimeType: "text/plain", sizeBytes: 1 }))
    await apiFetch("/api/files", { method: "POST", body: "contenido" })
    expect(calls.map((c) => `${c.method} ${c.url}`)).toEqual(["GET /api/auth/me", "POST /api/files"])
    expect(calls[1]?.csrf).toBe("tok-1")
  })

  it("renueva el token y reintenta una vez ante un 403 (CSRF caducado), conservando el cuerpo", async () => {
    setCsrfToken("viejo")
    let attempts = 0
    handler = (req) => {
      const path = new URL(req.url).pathname
      if (path === "/api/auth/me") return json(200, { ...ME, csrfToken: "nuevo" })
      attempts++
      return req.headers.get("X-CSRF-Token") === "nuevo"
        ? json(200, { ...ME, csrfToken: "nuevo" })
        : json(403, { error: { code: "forbidden", message: "acceso denegado" } })
    }
    const res = await api.POST("/api/auth/invitations/{token}/accept", {
      params: { path: { token: "t" } },
      body: { name: "Ana", password: "una-clave-larga" },
    })
    expect(res.response.status).toBe(200)
    expect(attempts).toBe(2)
    const posts = calls.filter((c) => c.method === "POST")
    expect(posts.map((c) => c.csrf)).toEqual(["viejo", "nuevo"])
    expect(posts[1]?.body).toBe(posts[0]?.body)
    expect(JSON.parse(posts[1]!.body!)).toEqual({ name: "Ana", password: "una-clave-larga" })
    expect(getCsrfToken()).toBe("nuevo")
  })

  it("también reintenta ante el código csrf_invalid", async () => {
    setCsrfToken("viejo")
    handler = (req) => {
      const path = new URL(req.url).pathname
      if (path === "/api/auth/me") return json(200, { ...ME, csrfToken: "nuevo" })
      return req.headers.get("X-CSRF-Token") === "nuevo"
        ? new Response(null, { status: 204 })
        : json(403, { error: { code: "csrf_invalid", message: "token CSRF no válido" } })
    }
    const res = await api.DELETE("/api/tags/{id}", { params: { path: { id: "t1" } } })
    expect(res.response.status).toBe(204)
    expect(calls.filter((c) => c.method === "DELETE").map((c) => c.csrf)).toEqual(["viejo", "nuevo"])
  })

  it("no reintenta un 403 con otro código (p. ej. falta de scope)", async () => {
    setCsrfToken("tok-1")
    handler = () => json(403, { error: { code: "insufficient_scope", message: "sin permiso" } })
    await expect(apiFetch("/api/files", { method: "POST", body: "x" })).rejects.toMatchObject({ status: 403 })
    expect(calls.filter((c) => c.method === "POST")).toHaveLength(1)
  })

  it("no reintenta en bucle si el 403 persiste (falta de permiso real)", async () => {
    setCsrfToken("tok-1")
    handler = (req) =>
      new URL(req.url).pathname === "/api/auth/me" ? json(200, { ...ME, csrfToken: "tok-2" }) : json(403, { error: { code: "forbidden", message: "acceso denegado" } })
    await expect(apiFetch("/api/files", { method: "POST", body: "x" })).rejects.toMatchObject({ status: 403, message: "acceso denegado" })
    expect(calls.filter((c) => c.method === "POST")).toHaveLength(2)
  })

  it("un 401 llama al manejador de sesión caducada", async () => {
    const onUnauthorized = vi.fn<() => void>()
    setUnauthorizedHandler(onUnauthorized)
    setCsrfToken("tok-1")
    handler = () => json(401, { error: { code: "unauthorized", message: "no autenticado" } })
    const res = await api.GET("/api/search", { params: { query: { q: "abc" } } })
    expect(res.response.status).toBe(401)
    expect(onUnauthorized).toHaveBeenCalledTimes(1)
    expect(getCsrfToken()).toBeNull()
  })

  it("un 401 de /api/auth/me o del login no redirige (es la respuesta esperada sin sesión)", async () => {
    const onUnauthorized = vi.fn<() => void>()
    setUnauthorizedHandler(onUnauthorized)
    handler = () => json(401, { error: { code: "unauthorized", message: "no autenticado" } })
    await api.GET("/api/auth/me")
    await api.POST("/api/auth/login", { body: { email: "a@b.c", password: "x" } })
    expect(onUnauthorized).not.toHaveBeenCalled()
  })

  it("guarda el csrfToken que devuelve el login", async () => {
    handler = () => json(200, { ...ME, csrfToken: "del-login" })
    await unwrap(api.POST("/api/auth/login", { body: { email: "a@b.c", password: "x" } }))
    expect(getCsrfToken()).toBe("del-login")
  })

  it("convierte {error:{code,message}} en ApiError y usa mensajes genéricos en español", async () => {
    handler = () => json(409, { error: { code: "conflict", message: "ya existe un registro con esos datos" } })
    await expect(unwrap(api.GET("/api/auth/me"))).rejects.toEqual(new ApiError(409, "conflict", "ya existe un registro con esos datos"))
    expect(toApiError(500, "<html>").message).toBe("Error del servidor. Intenta de nuevo.")
    expect(toApiError(429, null).message).toMatch(/Demasiadas solicitudes/)
  })

  it("envía las cookies de la sesión (credentials same-origin)", async () => {
    setCsrfToken("tok-1")
    let seen: RequestCredentials | undefined
    handler = (req) => {
      seen = req.credentials
      return json(200, { results: [] })
    }
    await api.GET("/api/search", { params: { query: { q: "abc" } } })
    expect(seen).toBe("same-origin")
  })
})
