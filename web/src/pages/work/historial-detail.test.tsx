import { screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, describe, expect, it, vi } from "vitest"
import { json, mockApi } from "@/test/api-mock"
import { renderRoute } from "@/test/router"
import { HistorialPage } from "./historial-detail"

const DETAIL = {
  id: "h1",
  title: "Cierre de diciembre",
  processId: "p1",
  processTitle: "Cierre mensual",
  processVersion: 3,
  ownerId: "u2",
  ownerName: "Luis",
  status: "PENDING",
  stepsTotal: 1,
  stepsDone: 0,
  createdAt: "2026-12-01T10:00:00Z",
  notes: null,
  steps: [{ id: "s1", processId: "p1", processTitle: "Revisar", position: 0, status: "PENDING", comments: [], attachments: [] }],
  canExecute: false,
  canComment: false,
  canDelete: false,
}

function render(detail: Record<string, unknown>) {
  const calls = mockApi((_r, c) => {
    if (c.path === "/api/historial/h1" && c.method === "GET") return json(200, detail)
    if (c.path === "/api/historial/h1/activity") return json(200, { items: [], nextCursor: null })
    if (c.path === "/api/historial/h1/start" && c.method === "POST") return json(200, { ...detail, status: "IN_PROGRESS" })
    return undefined
  })
  renderRoute("/historial/$id", HistorialPage, "/historial/h1")
  return calls
}

describe("HistorialPage", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("sin canExecute no ofrece iniciar, cancelar ni avanzar pasos", async () => {
    render(DETAIL)
    expect(await screen.findByRole("heading", { name: "Cierre de diciembre" })).toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Iniciar" })).not.toBeInTheDocument()
    expect(screen.queryByRole("button", { name: /Cancelar ejecución/ })).not.toBeInTheDocument()
    expect(screen.queryByRole("button", { name: "Eliminar ejecución" })).not.toBeInTheDocument()
  })

  it("con canExecute (p. ej. el superior del dueño) puede iniciarla aunque no sea el dueño", async () => {
    const calls = render({ ...DETAIL, canExecute: true, canComment: true })
    const user = userEvent.setup()
    const start = await screen.findAllByRole("button", { name: "Iniciar" })
    await user.click(start[0]!)
    await waitFor(() => expect(calls.filter((c) => c.path === "/api/historial/h1/start" && c.method === "POST")).toHaveLength(1))
    expect(screen.getByRole("button", { name: /Cancelar ejecución/ })).toBeInTheDocument()
  })

  it("canDelete muestra eliminar", async () => {
    render({ ...DETAIL, canDelete: true })
    expect(await screen.findByRole("button", { name: "Eliminar ejecución" })).toBeInTheDocument()
  })
})
