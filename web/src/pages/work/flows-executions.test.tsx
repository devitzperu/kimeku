import * as React from "react"
import { act, render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { createMemoryHistory, createRootRoute, createRouter, RouterProvider } from "@tanstack/react-router"
import { afterEach, describe, expect, it, vi } from "vitest"
import type { ExecutionFilters } from "@/api/flows"
import { EXECUTIONS_REFRESH_MS } from "@/api/flows"
import { json, mockApi, withQuery } from "@/test/api-mock"
import { FlowsExecutionsView } from "./flows-executions"

// jsdom no implementa estas APIs (las usa el Select de Radix).
const proto = Element.prototype as unknown as Record<string, unknown>
proto.scrollIntoView ??= () => {}
proto.hasPointerCapture ??= () => false
proto.releasePointerCapture ??= () => {}
// El router restaura el scroll al navegar.
window.scrollTo = () => {}

function item(id: string, status: string, extra: Record<string, unknown> = {}) {
  return {
    id,
    flowId: "f1",
    flowVersion: 3,
    status,
    triggeredBy: "cron",
    triggeredByUser: null,
    error: null,
    attempts: 1,
    runAfter: "2026-06-01T12:00:00Z",
    startedAt: "2026-06-01T12:00:01Z",
    finishedAt: null,
    createdAt: "2026-06-01T12:00:00Z",
    scheduledFor: "2026-06-01T12:00:00Z",
    flowName: "Cobranza diaria",
    processId: "p1",
    processTitle: "Cobranza",
    ...extra,
  }
}

function Harness({ initial, onFilters }: { initial: ExecutionFilters; onFilters?: (f: ExecutionFilters) => void }) {
  const [filters, setFilters] = React.useState(initial)
  return (
    <FlowsExecutionsView
      filters={filters}
      onFilters={(f) => {
        setFilters(f)
        onFilters?.(f)
      }}
    />
  )
}

function renderPage(initial: ExecutionFilters = {}, onFilters?: (f: ExecutionFilters) => void) {
  const rootRoute = createRootRoute({ component: () => withQuery(<Harness initial={initial} onFilters={onFilters} />) })
  const router = createRouter({ routeTree: rootRoute, history: createMemoryHistory({ initialEntries: ["/"] }) })
  return render(<RouterProvider router={router} />)
}

describe("Ejecuciones (lista global)", () => {
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it("lista las ejecuciones con flujo, proceso y disparador, y filtra por estado", async () => {
    const user = userEvent.setup()
    const calls = mockApi((_req, call) => {
      if (call.path === "/api/flow-executions") {
        const status = new URLSearchParams(call.search).get("status")
        const items = [item("e2", "FAILED", { triggeredBy: "manual", scheduledFor: null }), item("e1", "COMPLETED", { finishedAt: "2026-06-01T12:00:05Z" })]
        return json(200, { items: status ? items.filter((i) => i.status === status) : items, nextCursor: null })
      }
      if (call.path === "/api/flows") return json(200, { items: [], nextCursor: null })
      if (call.path === "/api/processes") return json(200, { items: [], nextCursor: null })
    })
    const onFilters = vi.fn<(f: ExecutionFilters) => void>()
    renderPage({}, onFilters)
    expect(await screen.findAllByRole("link", { name: "Cobranza diaria" })).toHaveLength(2)
    expect(screen.getAllByRole("link", { name: "Cobranza" })[0]).toHaveAttribute("href", "/procesos/p1")
    expect(screen.getByText("programado (cron)")).toBeInTheDocument()
    expect(screen.getByText("manual")).toBeInTheDocument()
    // Sin ejecuciones en curso no hay aviso de refresco.
    expect(screen.queryByRole("status")).not.toBeInTheDocument()

    await user.click(screen.getByRole("combobox", { name: "Filtrar por estado" }))
    await user.click(await screen.findByRole("option", { name: "Falló" }))
    expect(onFilters).toHaveBeenLastCalledWith({ status: "FAILED" })
    await waitFor(() => expect(screen.getAllByRole("link", { name: "Cobranza diaria" })).toHaveLength(1))
    expect(calls.some((c) => c.path === "/api/flow-executions" && c.search.includes("status=FAILED"))).toBe(true)
  })

  it("se refresca sola mientras hay ejecuciones en curso", async () => {
    let status = "RUNNING"
    let n = 0
    mockApi((_req, call) => {
      if (call.path === "/api/flow-executions") {
        n += 1
        return json(200, { items: [item("e1", status)], nextCursor: null })
      }
      if (call.path === "/api/flows" || call.path === "/api/processes") return json(200, { items: [], nextCursor: null })
    })
    vi.useFakeTimers({ shouldAdvanceTime: true })
    renderPage()
    expect(await screen.findByRole("status")).toHaveTextContent(/se actualiza sola/)
    expect(n).toBe(1)
    status = "COMPLETED"
    await act(async () => {
      await vi.advanceTimersByTimeAsync(EXECUTIONS_REFRESH_MS + 100)
    })
    await waitFor(() => expect(n).toBe(2))
    await waitFor(() => expect(screen.queryByRole("status")).not.toBeInTheDocument())
    // Ya terminó: no vuelve a consultar.
    await act(async () => {
      await vi.advanceTimersByTimeAsync(EXECUTIONS_REFRESH_MS * 2)
    })
    expect(n).toBe(2)
  })

  it("muestra el estado vacío según los filtros", async () => {
    mockApi((_req, call) => {
      if (call.path === "/api/flow-executions" || call.path === "/api/flows" || call.path === "/api/processes") return json(200, { items: [], nextCursor: null })
    })
    renderPage({ status: "CANCELLED" })
    expect(await screen.findByText("Ninguna ejecución coincide con los filtros.")).toBeInTheDocument()
  })
})
