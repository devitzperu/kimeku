/**
 * Cliente de la API de Kimeku.
 *
 * - `api`: cliente tipado (openapi-fetch) generado desde `openapi.json` → `schema.d.ts`.
 * - `apiFetch`: `fetch` con las mismas reglas, para casos sin tipo (p. ej. multipart a /api/files).
 *
 * Reglas comunes (en `kimekuFetch`):
 * - `credentials: "same-origin"` (cookie de sesión `kimeku_session`, HttpOnly).
 * - En POST/PUT/PATCH/DELETE envía `X-CSRF-Token`. El token vive solo en memoria y sale de
 *   `GET /api/auth/me` (o de la respuesta de login). Si falta, se pide antes de enviar.
 * - 403 (`csrf_invalid` o `forbidden`) en una petición que modifica datos: se renueva el token y se reintenta UNA vez
 *   (el servidor rechaza un CSRF inválido antes de ejecutar el handler, así que reintentar es seguro).
 * - 401: se avisa al manejador de "sin sesión" (por defecto redirige a /login?next=...).
 * - Errores con forma `{"error":{"code","message"}}` → `ApiError`.
 */
import createClient from "openapi-fetch"
import type { components, paths } from "./schema"

export type Schemas = components["schemas"]
/** Roles del panel. El esquema los expone como `string`; aquí los acotamos. */
export type Role = "ADMIN" | "EDITOR" | "VIEWER" | "CLIENT"
export type Me = Omit<Schemas["MeResponse"], "role"> & { role: Role }

const CSRF_HEADER = "X-CSRF-Token"
const UNSAFE_METHODS = new Set(["POST", "PUT", "PATCH", "DELETE"])
/** Rutas donde un 401 es una respuesta esperada y no debe redirigir. */
const NO_REDIRECT_PATHS = ["/api/auth/me", "/api/auth/login", "/api/auth/invitations/"]

export class ApiError extends Error {
  readonly status: number
  readonly code: string
  constructor(status: number, code: string, message: string) {
    super(message)
    this.name = "ApiError"
    this.status = status
    this.code = code
  }
}

const GENERIC_MESSAGES: Record<number, string> = {
  400: "Datos no válidos",
  401: "Tu sesión expiró. Vuelve a iniciar sesión.",
  403: "No tienes permiso para esta acción",
  404: "No encontrado",
  409: "Conflicto con datos existentes",
  413: "Archivo demasiado grande",
  415: "Tipo de archivo no permitido",
  429: "Demasiadas solicitudes. Intenta en unos segundos.",
}

/** Construye un `ApiError` a partir del cuerpo `{error:{code,message}}` (o de lo que llegue). */
export function toApiError(status: number, body: unknown): ApiError {
  const detail =
    body && typeof body === "object" && "error" in body && body.error && typeof body.error === "object"
      ? (body.error as { code?: unknown; message?: unknown })
      : null
  const code = typeof detail?.code === "string" ? detail.code : status >= 500 ? "internal" : "error"
  const message =
    typeof detail?.message === "string" && detail.message
      ? detail.message
      : (GENERIC_MESSAGES[status] ?? (status >= 500 ? "Error del servidor. Intenta de nuevo." : "Error inesperado"))
  return new ApiError(status, code, message)
}

export async function readApiError(res: Response): Promise<ApiError> {
  const body = await res
    .clone()
    .json()
    .catch(() => null)
  return toApiError(res.status, body)
}

// ── Token CSRF (en memoria) ─────────────────────────────────────────────

let csrfToken: string | null = null
let csrfInflight: Promise<string | null> | null = null

export function getCsrfToken(): string | null {
  return csrfToken
}
export function setCsrfToken(token: string | null): void {
  csrfToken = token
}

/** Pide `/api/auth/me` y guarda el `csrfToken`. Devuelve null si no hay sesión. */
export function refreshCsrfToken(): Promise<string | null> {
  csrfInflight ??= (async () => {
    try {
      const res = await baseFetch(new URL("/api/auth/me", window.location.origin), { credentials: "same-origin", headers: { Accept: "application/json" } })
      if (!res.ok) {
        csrfToken = null
        return null
      }
      const me = (await res.json()) as Partial<Me>
      csrfToken = typeof me.csrfToken === "string" ? me.csrfToken : null
      return csrfToken
    } catch {
      return null
    } finally {
      csrfInflight = null
    }
  })()
  return csrfInflight
}

// ── Manejador de 401 ───────────────────────────────────────────────────

export type UnauthorizedHandler = () => void

function defaultUnauthorized() {
  const { pathname, search } = window.location
  if (pathname === "/login" || pathname.startsWith("/invite/")) return
  const next = encodeURIComponent(pathname + search)
  window.location.assign(`/login?next=${next}`)
}

let onUnauthorized: UnauthorizedHandler = defaultUnauthorized

/** Permite al router reemplazar la redirección por una navegación SPA. */
export function setUnauthorizedHandler(handler: UnauthorizedHandler | null): void {
  onUnauthorized = handler ?? defaultUnauthorized
}

// ── fetch base ─────────────────────────────────────────────────────────

/** Se resuelve en cada llamada para que los tests puedan reemplazar `globalThis.fetch`. */
function baseFetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  return globalThis.fetch(input, init)
}

function pathOf(req: Request): string {
  try {
    return new URL(req.url, window.location.origin).pathname
  } catch {
    return req.url
  }
}

/**
 * `fetch` con las reglas de Kimeku. Acepta lo mismo que `fetch`.
 * No lanza por códigos HTTP: devuelve la respuesta (openapi-fetch la interpreta).
 */
export async function kimekuFetch(input: RequestInfo | URL, init?: RequestInit): Promise<Response> {
  const target = typeof input === "string" && input.startsWith("/") ? new URL(input, window.location.origin) : input
  const request = new Request(target, { credentials: "same-origin", ...init })
  const method = request.method.toUpperCase()
  const unsafe = UNSAFE_METHODS.has(method)
  // Guardamos una copia por si hay que reintentar (el cuerpo solo se puede leer una vez).
  const retryCopy = unsafe ? request.clone() : null

  const send = async (req: Request, token: string | null) => {
    if (unsafe && token) req.headers.set(CSRF_HEADER, token)
    return baseFetch(req)
  }

  let token = csrfToken
  if (unsafe && !token && !isAnonymousEndpoint(pathOf(request))) token = await refreshCsrfToken()

  let res = await send(request, token)

  if (res.status === 403 && unsafe && retryCopy) {
    const err = await readApiError(res)
    // El servidor responde `csrf_invalid` (o `forbidden` en versiones anteriores, que no
    // distinguían CSRF de falta de permiso); reintentamos una sola vez con un token renovado.
    if (err.code === "forbidden" || err.code === "csrf_invalid") {
      const fresh = await refreshCsrfToken()
      if (fresh && fresh !== token) res = await send(retryCopy, fresh)
    }
  }

  if (res.status === 401) {
    const path = pathOf(request)
    csrfToken = null
    if (!NO_REDIRECT_PATHS.some((p) => path.startsWith(p))) onUnauthorized()
  }

  // Login / aceptar invitación / me devuelven el token: lo guardamos.
  if (res.ok && isSessionEndpoint(pathOf(request))) {
    const body = (await res
      .clone()
      .json()
      .catch(() => null)) as Partial<Me> | null
    if (body && typeof body.csrfToken === "string") csrfToken = body.csrfToken
  }
  if (res.ok && pathOf(request) === "/api/auth/logout") csrfToken = null

  return res
}

function isAnonymousEndpoint(path: string): boolean {
  return path === "/api/auth/login" || path.startsWith("/api/auth/invitations/")
}
function isSessionEndpoint(path: string): boolean {
  return path === "/api/auth/me" || path === "/api/auth/login" || /^\/api\/auth\/invitations\/[^/]+\/accept$/.test(path)
}

// ── Clientes ───────────────────────────────────────────────────────────

/** Cliente tipado. Las rutas del esquema ya incluyen el prefijo `/api`. */
export const api = createClient<paths>({
  baseUrl: typeof window === "undefined" ? "" : window.location.origin,
  credentials: "same-origin",
  fetch: (req: Request) => kimekuFetch(req),
})

/** `fetch` sin tipos con las mismas reglas; lanza `ApiError` si la respuesta no es 2xx. */
export async function apiFetch<T = unknown>(path: string, init?: RequestInit): Promise<T> {
  const res = await kimekuFetch(path, init)
  if (!res.ok) throw await readApiError(res)
  if (res.status === 204) return undefined as T
  const type = res.headers.get("content-type") ?? ""
  return (type.includes("application/json") ? await res.json() : await res.text()) as T
}

/**
 * Convierte el resultado de openapi-fetch en datos o lanza `ApiError`.
 * Uso: `const me = await unwrap(api.GET("/api/auth/me"))`.
 */
export async function unwrap<D>(
  promise: Promise<{ data?: D; error?: unknown; response: Response }>,
): Promise<D> {
  const { data, error, response } = await promise
  if (!response.ok || error !== undefined) throw toApiError(response.status, error)
  return data as D
}
