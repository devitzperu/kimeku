/**
 * Tiempo real del portal: `EventSource('/api/portal/stream')`.
 *
 * Eventos del servidor: `ready`, `todo:upsert` (`{type, todo}`), `todo:delete` (`{type, id}`),
 * `resync` (recargar la lista) y `ping`. El stream dura como mucho 1 h y cada usuario puede tener
 * 5 abiertos (429). `EventSource` no expone el código HTTP, así que cuando la conexión se cierra
 * se consulta el código con una petición aparte (abortada en cuanto llegan las cabeceras) para
 * distinguir 429 (límite) y 401/403 (sesión terminada) de un corte de red.
 */
import type { Schemas } from "@/api/client"

export type PortalTodo = Schemas["PortalTodo"]
export type StreamStatus = "connecting" | "live" | "retrying" | "limited" | "closed"

export type StreamHandlers = {
  onUpsert: (todo: PortalTodo) => void
  onDelete: (id: string) => void
  /** Recargar todo (evento `resync` o reconexión tras un corte). */
  onResync: () => void
  onStatus: (status: StreamStatus, retryInMs?: number) => void
}

export type StreamDeps = {
  createEventSource: (url: string) => EventSource
  /** Devuelve el código HTTP del stream (sin quedarse con la conexión abierta). */
  probe: (url: string) => Promise<number | null>
  setTimeout: (fn: () => void, ms: number) => unknown
  clearTimeout: (id: unknown) => void
}

export const STREAM_URL = "/api/portal/stream"
export const BASE_DELAY_MS = 1_000
export const MAX_DELAY_MS = 60_000
/** Tras un 429 se espera más: hay demasiadas pestañas abiertas. */
export const LIMITED_DELAY_MS = 30_000

export async function probeStatus(url: string): Promise<number | null> {
  const ctrl = new AbortController()
  try {
    const res = await fetch(url, { credentials: "same-origin", headers: { Accept: "text/event-stream" }, signal: ctrl.signal })
    return res.status
  } catch {
    return null
  } finally {
    ctrl.abort()
  }
}

export const defaultDeps: StreamDeps = {
  createEventSource: (url) => new EventSource(url, { withCredentials: true }),
  probe: probeStatus,
  setTimeout: (fn, ms) => globalThis.setTimeout(fn, ms),
  clearTimeout: (id) => globalThis.clearTimeout(id as ReturnType<typeof setTimeout>),
}

function parse(data: unknown): Record<string, unknown> | null {
  if (typeof data !== "string") return null
  try {
    const v: unknown = JSON.parse(data)
    return v && typeof v === "object" ? (v as Record<string, unknown>) : null
  } catch {
    return null
  }
}

function isPortalTodo(v: unknown): v is PortalTodo {
  return Boolean(v && typeof v === "object" && typeof (v as PortalTodo).id === "string" && typeof (v as PortalTodo).title === "string")
}

/** Abre el stream y reconecta con espera exponencial. Devuelve la función para cerrarlo. */
export function connectPortalStream(handlers: StreamHandlers, deps: StreamDeps = defaultDeps): () => void {
  let es: EventSource | null = null
  let timer: unknown = null
  let attempt = 0
  let stopped = false
  let hadConnection = false

  const schedule = (delay: number, status: StreamStatus) => {
    handlers.onStatus(status, delay)
    timer = deps.setTimeout(() => {
      timer = null
      open()
    }, delay)
  }

  const onClosed = async () => {
    es?.close()
    es = null
    if (stopped) return
    const status = await deps.probe(STREAM_URL)
    if (stopped) return
    if (status === 401 || status === 403) {
      handlers.onStatus("closed")
      return
    }
    attempt += 1
    if (status === 429) {
      schedule(Math.min(LIMITED_DELAY_MS * attempt, MAX_DELAY_MS * 5), "limited")
      return
    }
    schedule(Math.min(BASE_DELAY_MS * 2 ** (attempt - 1), MAX_DELAY_MS), "retrying")
  }

  function open() {
    if (stopped) return
    handlers.onStatus(attempt === 0 ? "connecting" : "retrying")
    const source = deps.createEventSource(STREAM_URL)
    es = source
    source.addEventListener("ready", () => {
      // Tras una reconexión pudimos perder eventos: recargar.
      if (hadConnection) handlers.onResync()
      hadConnection = true
      attempt = 0
      handlers.onStatus("live")
    })
    source.addEventListener("todo:upsert", (e) => {
      const msg = parse(e.data)
      if (msg && isPortalTodo(msg.todo)) handlers.onUpsert(msg.todo)
    })
    source.addEventListener("todo:delete", (e) => {
      const msg = parse(e.data)
      if (msg && typeof msg.id === "string") handlers.onDelete(msg.id)
    })
    source.addEventListener("resync", () => handlers.onResync())
    source.addEventListener("error", () => {
      // CONNECTING: el navegador reintenta solo (corte después de conectar). CLOSED: no reintentará.
      if (source.readyState === 2 /* CLOSED */) void onClosed()
      else handlers.onStatus("retrying")
    })
  }

  open()
  return () => {
    stopped = true
    if (timer !== null) deps.clearTimeout(timer)
    es?.close()
    es = null
  }
}

/** Aplica un upsert/delete a la lista en caché (orden: vencimiento ascendente, sin fecha al final). */
export function applyUpsert(list: PortalTodo[] | undefined, todo: PortalTodo): PortalTodo[] {
  const next = (list ?? []).filter((t) => t.id !== todo.id)
  next.push(todo)
  return next.sort((a, b) => {
    if (!a.dueAt && !b.dueAt) return a.title.localeCompare(b.title)
    if (!a.dueAt) return 1
    if (!b.dueAt) return -1
    return a.dueAt.localeCompare(b.dueAt)
  })
}

export function applyDelete(list: PortalTodo[] | undefined, id: string): PortalTodo[] {
  return (list ?? []).filter((t) => t.id !== id)
}
