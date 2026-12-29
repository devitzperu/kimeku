import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, describe, expect, it, vi } from "vitest"
import { json, mockApi } from "@/test/api-mock"
import { renderRoute } from "@/test/router"
import { TodoDetailPage } from "./todo-detail"

const TODO = {
  id: "t1",
  ownerId: "u2",
  ownerName: "Luis",
  title: "Cerrar el mes",
  description: null,
  status: "PENDING",
  priority: 0,
  processId: "p1",
  processTitle: "Cierre mensual",
  visibleToClient: false,
  tags: [],
  createdAt: "2026-12-01T10:00:00Z",
  updatedAt: "2026-12-01T10:00:00Z",
  historialId: null,
  historialStatus: null,
  canEdit: false,
  canTransition: false,
}

function render(todo: Record<string, unknown>, extra?: (c: { method: string; path: string }) => Response | undefined) {
  const calls = mockApi((_r, c) => {
    if (c.path === "/api/todos/t1" && c.method === "GET") return json(200, todo)
    if (c.path === "/api/todos/t1/events") return json(200, [])
    return extra?.(c)
  })
  renderRoute("/todos/$id", TodoDetailPage, "/todos/t1")
  return calls
}

describe("TodoDetailPage", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("sin capacidades (p. ej. su jefe) no ofrece editar, transiciones ni iniciar ejecución", async () => {
    render(TODO)
    expect(await screen.findByRole("heading", { name: "Cerrar el mes" })).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Editar" })).not.toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Eliminar" })).not.toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Iniciar" })).not.toBeInTheDocument()
    expect(screen.queryByRole("button", { name: /Iniciar ejecución/ })).not.toBeInTheDocument()
  })

  it("con canEdit y canTransition muestra las acciones del dueño", async () => {
    render({ ...TODO, canEdit: true, canTransition: true })
    expect(await screen.findByRole("button", { name: "Editar" })).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Eliminar" })).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Iniciar" })).toBeInTheDocument()
    expect(screen.getByRole("button", { name: "Completar" })).toBeInTheDocument()
  })

  it("inicia la ejecución del proceso vinculado y navega al historial", async () => {
    const calls = render({ ...TODO, canEdit: true, canTransition: true }, (c) =>
      c.path === "/api/todos/t1/start-historial" && c.method === "POST"
        ? json(201, { historialId: "h9", todo: { ...TODO, status: "IN_PROGRESS", historialId: "h9", historialStatus: "PENDING", canEdit: true, canTransition: true } })
        : undefined,
    )
    const user = userEvent.setup()
    await user.click(await screen.findByRole("button", { name: /Iniciar ejecución del proceso/ }))
    await waitFor(() => expect(calls.filter((c) => c.path === "/api/todos/t1/start-historial")).toHaveLength(1))
    expect(await screen.findByTestId("elsewhere")).toHaveTextContent("/historial/h9")
  })

  it("sin proceso o con un historial ya iniciado no ofrece iniciar otro", async () => {
    render({ ...TODO, canEdit: true, canTransition: true, historialId: "h1", historialStatus: "IN_PROGRESS", status: "IN_PROGRESS" })
    expect(await screen.findByRole("link", { name: /Ver ejecución \(en curso\)/ })).toHaveAttribute("href", "/historial/h1")
    expect(screen.queryByRole("button", { name: /Iniciar ejecución/ })).not.toBeInTheDocument()
  })
})
