import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, describe, expect, it, vi } from "vitest"
import type { ProcessListItem } from "@/api/processes"
import { json, mockApi, withQuery } from "@/test/api-mock"
import { ProcessTreePanel } from "./process-tree-panel"

const item = (id: string, title: string, position: number, parentId: string | null = null): ProcessListItem => ({
  id,
  title,
  position,
  parentId,
  version: 1,
  areaIds: [],
  clientIds: [],
  tagIds: [],
  updatedAt: "2026-12-01T00:00:00Z",
})

const ITEMS = [item("a", "Alta de cliente", 0), item("b", "Facturación", 1), item("c", "Cierre", 2)]

function renderTree() {
  return render(withQuery(<ProcessTreePanel items={ITEMS} canEdit renderLabel={(n) => <span>{n.title}</span>} />))
}

describe("ProcessTreePanel", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("reordenar hermanos llama a POST /api/processes/reorder con el orden completo", async () => {
    const calls = mockApi((_req, c) => (c.path === "/api/processes/reorder" ? json(200, { parentId: null, items: [] }) : undefined))
    const user = userEvent.setup()
    renderTree()
    screen.getByRole("button", { name: "Mover «Alta de cliente»" }).focus()
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}")
    await waitFor(() => expect(calls.some((c) => c.path === "/api/processes/reorder")).toBe(true))
    const call = calls.find((c) => c.path === "/api/processes/reorder")!
    expect(call.method).toBe("POST")
    expect(call.body).toEqual({ parentId: null, orderedIds: ["b", "a", "c"] })
  })

  it("anidar bajo el anterior llama a POST /api/processes/{id}/move con padre y posición", async () => {
    const calls = mockApi((_req, c) => (c.path === "/api/processes/b/move" ? json(200, { id: "b", parentId: "a", position: 0 }) : undefined))
    const user = userEvent.setup()
    renderTree()
    screen.getByRole("button", { name: "Mover «Facturación»" }).focus()
    await user.keyboard("{Alt>}{ArrowRight}{/Alt}")
    await waitFor(() => expect(calls.some((c) => c.path === "/api/processes/b/move")).toBe(true))
    expect(calls.find((c) => c.path === "/api/processes/b/move")?.body).toEqual({ parentId: "a", position: 0 })
  })

  it("si la API falla, el árbol vuelve a su orden anterior", async () => {
    mockApi((_req, c) => (c.path === "/api/processes/reorder" ? json(403, { error: { code: "insufficient_scope", message: "sin permiso" } }) : undefined))
    const user = userEvent.setup()
    renderTree()
    screen.getByRole("button", { name: "Mover «Alta de cliente»" }).focus()
    await user.keyboard("{Alt>}{ArrowDown}{/Alt}")
    await waitFor(() => {
      const titles = screen.getAllByRole("treeitem").map((li) => li.textContent)
      expect(titles[0]).toContain("Alta de cliente")
    })
  })

  it("sin permiso de edición no muestra asas de arrastre", () => {
    mockApi(() => undefined)
    render(withQuery(<ProcessTreePanel items={ITEMS} canEdit={false} renderLabel={(n) => <span>{n.title}</span>} />))
    expect(screen.queryByRole("button", { name: /Mover/ })).not.toBeInTheDocument()
  })
})
