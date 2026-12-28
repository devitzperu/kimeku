import { act, render, screen, waitFor } from "@testing-library/react"
import { QueryClient, QueryClientProvider, useQuery } from "@tanstack/react-query"
import { describe, expect, it, vi } from "vitest"
import { applyDelete, applyUpsert, connectPortalStream, type PortalTodo, type StreamDeps, type StreamHandlers } from "./portal-stream"
import { portalTodosKey, usePortalStream } from "./use-portal-stream"

/** EventSource falso: permite emitir eventos con nombre y simular cierres. */
class FakeEventSource {
  static instances: FakeEventSource[] = []
  readyState = 0
  closed = false
  listeners = new Map<string, ((e: MessageEvent) => void)[]>()
  constructor(public url: string) {
    FakeEventSource.instances.push(this)
  }
  addEventListener(type: string, fn: (e: MessageEvent) => void) {
    this.listeners.set(type, [...(this.listeners.get(type) ?? []), fn])
  }
  emit(type: string, data?: unknown) {
    if (type === "ready") this.readyState = 1
    const e = new MessageEvent(type, { data: data === undefined ? "{}" : JSON.stringify(data) })
    this.listeners.get(type)?.forEach((fn) => fn(e))
  }
  fail(readyState: 0 | 2) {
    this.readyState = readyState
    this.listeners.get("error")?.forEach((fn) => fn(new MessageEvent("error")))
  }
  close() {
    this.closed = true
    this.readyState = 2
  }
}

function setup(probeStatus: number | null = 200) {
  FakeEventSource.instances = []
  const timers: { fn: () => void; ms: number }[] = []
  const deps: StreamDeps = {
    createEventSource: (url) => new FakeEventSource(url) as unknown as EventSource,
    probe: vi.fn<StreamDeps["probe"]>(async () => probeStatus),
    setTimeout: (fn, ms) => timers.push({ fn, ms }),
    clearTimeout: () => {},
  }
  const handlers = {
    onUpsert: vi.fn<StreamHandlers["onUpsert"]>(),
    onDelete: vi.fn<StreamHandlers["onDelete"]>(),
    onResync: vi.fn<StreamHandlers["onResync"]>(),
    onStatus: vi.fn<StreamHandlers["onStatus"]>(),
  }
  return { deps, handlers, timers, es: () => FakeEventSource.instances.at(-1) as FakeEventSource }
}

const todo = (id: string, dueAt: string | null = null, extra: Partial<PortalTodo> = {}): PortalTodo => ({
  id,
  title: `T ${id}`,
  status: "PENDING",
  dueAt,
  processTitle: null,
  ...extra,
})

describe("connectPortalStream", () => {
  it("abre /api/portal/stream y procesa todo:upsert, todo:delete y resync", () => {
    const { deps, handlers, es } = setup()
    connectPortalStream(handlers, deps)
    expect(es().url).toBe("/api/portal/stream")
    es().emit("ready", { ok: true })
    expect(handlers.onStatus).toHaveBeenLastCalledWith("live")

    es().emit("todo:upsert", { type: "todo:upsert", todo: todo("a") })
    expect(handlers.onUpsert).toHaveBeenCalledWith(expect.objectContaining({ id: "a", processTitle: null }))
    es().emit("todo:delete", { type: "todo:delete", id: "a" })
    expect(handlers.onDelete).toHaveBeenCalledWith("a")
    es().emit("resync")
    expect(handlers.onResync).toHaveBeenCalledTimes(1)
    // ready inicial no recarga; ping se ignora; datos corruptos tampoco rompen nada.
    es().emit("ping")
    es().listeners.get("todo:upsert")?.forEach((fn) => fn(new MessageEvent("todo:upsert", { data: "{no json" })))
    expect(handlers.onUpsert).toHaveBeenCalledTimes(1)
  })

  it("ante 429 avisa (limited) y reintenta con espera creciente", async () => {
    const { deps, handlers, timers, es } = setup(429)
    connectPortalStream(handlers, deps)
    es().fail(2)
    await waitFor(() => expect(timers).toHaveLength(1))
    expect(handlers.onStatus).toHaveBeenLastCalledWith("limited", 30_000)
    timers[0]?.fn()
    expect(FakeEventSource.instances).toHaveLength(2)
    es().fail(2)
    await waitFor(() => expect(timers).toHaveLength(2))
    expect(timers[1]?.ms).toBe(60_000)
  })

  it("corte de red: backoff exponencial y recarga al reconectar", async () => {
    const { deps, handlers, timers, es } = setup(null)
    connectPortalStream(handlers, deps)
    es().emit("ready")
    es().fail(2)
    await waitFor(() => expect(timers).toHaveLength(1))
    expect(handlers.onStatus).toHaveBeenLastCalledWith("retrying", 1_000)
    timers[0]?.fn()
    es().fail(2)
    await waitFor(() => expect(timers).toHaveLength(2))
    expect(timers[1]?.ms).toBe(2_000)
    timers[1]?.fn()
    es().emit("ready")
    // Pudimos perder eventos durante el corte: se recarga la lista.
    expect(handlers.onResync).toHaveBeenCalledTimes(1)
    expect(handlers.onStatus).toHaveBeenLastCalledWith("live")
  })

  it("sesión terminada (401) no reintenta; cerrar detiene todo", async () => {
    const { deps, handlers, timers, es } = setup(401)
    const stop = connectPortalStream(handlers, deps)
    es().fail(2)
    await waitFor(() => expect(handlers.onStatus).toHaveBeenLastCalledWith("closed"))
    expect(timers).toHaveLength(0)
    stop()
    expect(es().closed).toBe(true)
  })
})

describe("applyUpsert / applyDelete", () => {
  it("reemplaza, inserta ordenando por vencimiento (sin fecha al final) y elimina", () => {
    let list = [todo("a", "2030-01-02T00:00:00Z"), todo("b")]
    list = applyUpsert(list, todo("c", "2030-01-01T00:00:00Z"))
    expect(list.map((t) => t.id)).toEqual(["c", "a", "b"])
    list = applyUpsert(list, todo("a", "2030-01-02T00:00:00Z", { status: "COMPLETED" }))
    expect(list.find((t) => t.id === "a")?.status).toBe("COMPLETED")
    expect(list).toHaveLength(3)
    expect(applyDelete(list, "c").map((t) => t.id)).toEqual(["a", "b"])
  })
})

function Probe({ deps }: { deps: StreamDeps }) {
  const { status } = usePortalStream(deps)
  const { data } = useQuery<PortalTodo[]>({ queryKey: portalTodosKey, queryFn: () => Promise.resolve([]), staleTime: Infinity })
  return (
    <div>
      <p data-testid="status">{status}</p>
      <ul>
        {data?.map((t) => (
          <li key={t.id}>
            {t.title}:{t.status}
          </li>
        ))}
      </ul>
    </div>
  )
}

describe("usePortalStream", () => {
  it("actualiza la caché de actividades con los eventos", async () => {
    const { deps, es } = setup()
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    qc.setQueryData(portalTodosKey, [todo("a")])
    render(
      <QueryClientProvider client={qc}>
        <Probe deps={deps} />
      </QueryClientProvider>,
    )
    act(() => es().emit("ready"))
    expect(screen.getByTestId("status")).toHaveTextContent("live")
    act(() => es().emit("todo:upsert", { type: "todo:upsert", todo: todo("a", null, { status: "IN_PROGRESS" }) }))
    act(() => es().emit("todo:upsert", { type: "todo:upsert", todo: todo("b") }))
    expect(await screen.findByText("T a:IN_PROGRESS")).toBeInTheDocument()
    expect(screen.getByText("T b:PENDING")).toBeInTheDocument()
    act(() => es().emit("todo:delete", { type: "todo:delete", id: "a" }))
    await waitFor(() => expect(screen.queryByText(/T a:/)).not.toBeInTheDocument())

    const spy = vi.spyOn(qc, "invalidateQueries")
    act(() => es().emit("resync"))
    expect(spy).toHaveBeenCalledWith({ queryKey: ["portal"] })
  })
})
