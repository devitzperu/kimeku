import { screen, within } from "@testing-library/react"
import { afterEach, describe, expect, it, vi } from "vitest"
import { json, mockApi } from "@/test/api-mock"
import { renderRoute } from "@/test/router"
import { InicioPage } from "./inicio"

const COUNTS = { pending: 4, inProgress: 2, completed: 7, cancelled: 0, overdue: 1, total: 13 }

describe("InicioPage", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("usa los conteos del servidor y el feed de actividad visible (no la auditoría global)", async () => {
    const calls = mockApi((_r, c) => {
      if (c.path === "/api/todos/counts") return json(200, c.search.includes("team=true") ? { ...COUNTS, pending: 3, inProgress: 0, total: 3 } : COUNTS)
      if (c.path === "/api/activity/feed")
        return json(200, {
          items: [
            {
              id: 7,
              entityType: "todo",
              entityId: "t1",
              entityTitle: "Cerrar el mes",
              action: "created",
              actorId: "u2",
              actorName: "Luis",
              actorKind: "user",
              reason: null,
              createdAt: new Date().toISOString(),
            },
          ],
          nextCursor: null,
        })
      if (c.path === "/api/processes") return json(200, { items: [], truncated: false })
      if (c.path === "/api/historial" || c.path === "/api/bitacora") return json(200, { items: [], nextCursor: null })
      return undefined
    })
    renderRoute("/", InicioPage, "/")
    const pending = await screen.findByRole("link", { name: /Mis actividades pendientes/ })
    expect(await within(pending).findByText("4")).toBeInTheDocument()
    expect(await within(screen.getByRole("link", { name: /Mis actividades en curso/ })).findByText("2")).toBeInTheDocument()
    expect(await within(await screen.findByRole("link", { name: /Mis actividades vencidas/ })).findByText("1")).toBeInTheDocument()
    expect(await within(await screen.findByRole("link", { name: /Abiertas en mi equipo/ })).findByText("3")).toBeInTheDocument()
    expect(await screen.findByText(/«Cerrar el mes»/)).toBeInTheDocument()
    expect(screen.getByText("Luis")).toBeInTheDocument()
    expect(calls.some((c) => c.path === "/api/activity")).toBe(false)
    // Ya no se cuentan las actividades paginando la lista.
    expect(calls.some((c) => c.path === "/api/todos")).toBe(false)
  })

  it("sin equipo ni vencidas no muestra esos indicadores", async () => {
    mockApi((_r, c) => {
      if (c.path === "/api/todos/counts") return json(200, c.search.includes("team=true") ? { pending: 0, inProgress: 0, completed: 0, cancelled: 0, overdue: 0, total: 0 } : { ...COUNTS, overdue: 0 })
      if (c.path === "/api/activity/feed") return json(200, { items: [], nextCursor: null })
      if (c.path === "/api/processes") return json(200, { items: [], truncated: false })
      if (c.path === "/api/historial" || c.path === "/api/bitacora") return json(200, { items: [], nextCursor: null })
      return undefined
    })
    renderRoute("/", InicioPage, "/")
    expect(await screen.findByText("Sin actividad reciente")).toBeInTheDocument()
    expect(screen.queryByRole("link", { name: /vencidas/ })).not.toBeInTheDocument()
    expect(screen.queryByRole("link", { name: /mi equipo/ })).not.toBeInTheDocument()
  })
})
