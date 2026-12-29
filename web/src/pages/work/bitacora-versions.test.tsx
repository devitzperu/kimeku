import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, describe, expect, it, vi } from "vitest"
import type { BitacoraDetail } from "@/api/bitacora"
import { json, mockApi, withQuery } from "@/test/api-mock"
import { BitacoraVersions } from "./bitacora-detail"

const ENTRY: BitacoraDetail = {
  id: "b1",
  title: "Editada",
  description: "uno\nDOS",
  version: 3,
  authorId: "u1",
  authorName: "Ana",
  processes: [{ id: "p1", title: "Cierre mensual" }],
  attachments: [],
  versionsCount: 2,
  createdAt: "2026-12-01T10:00:00Z",
  updatedAt: "2026-12-03T10:00:00Z",
  canEdit: true,
  canRestore: true,
  canDelete: false,
}

const VERSIONS = [
  { id: "v1", version: 1, note: null, editedBy: "u1", editedByName: "Ana", createdAt: "2026-12-01T10:00:00Z" },
  { id: "v2", version: 2, note: "corrección", editedBy: "u1", editedByName: "Ana", createdAt: "2026-12-02T10:00:00Z" },
]

describe("BitacoraVersions", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("compara con el diff del servidor (de la última guardada a la actual) y muestra títulos de procesos", async () => {
    const calls = mockApi((_r, c) => {
      if (c.path === "/api/bitacora/b1/versions") return json(200, VERSIONS)
      if (c.path === "/api/bitacora/b1/versions/2/diff/current")
        return json(200, {
          from: 2,
          to: 3,
          changes: [
            { field: "processIds", old: [], new: ["p1"] },
            { field: "title", old: "Original", new: "Editada", lines: [] },
          ],
        })
      return undefined
    })
    render(withQuery(<BitacoraVersions entry={ENTRY} />))
    expect(await screen.findByText("Original")).toBeInTheDocument()
    expect(screen.getAllByText(/Cierre mensual/).length).toBeGreaterThan(0)
    expect(calls.map((c) => c.path)).toContain("/api/bitacora/b1/versions/2/diff/current")
  })

  it("restaurar pide confirmación y llama a POST …/versions/{v}/restore", async () => {
    const calls = mockApi((_r, c) => {
      if (c.path === "/api/bitacora/b1/versions") return json(200, VERSIONS)
      if (c.path.includes("/diff/")) return json(200, { from: 2, to: 3, changes: [] })
      if (c.path === "/api/bitacora/b1/versions/1/restore" && c.method === "POST")
        return json(200, { bitacora: { ...ENTRY, version: 4, title: "Original" }, restoredFrom: 1, skippedProcessIds: ["p9"] })
      return undefined
    })
    const user = userEvent.setup()
    render(withQuery(<BitacoraVersions entry={ENTRY} />))
    await user.click(await screen.findByRole("button", { name: "Restaurar v1" }))
    const dialog = await screen.findByRole("dialog")
    expect(within(dialog).getByText("¿Restaurar la versión 1?")).toBeInTheDocument()
    expect(calls.some((c) => c.path.endsWith("/restore"))).toBe(false)
    await user.click(within(dialog).getByRole("button", { name: "Restaurar" }))
    await waitFor(() => expect(calls.filter((c) => c.path === "/api/bitacora/b1/versions/1/restore")).toHaveLength(1))
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument())
  })

  it("sin canRestore no ofrece restaurar", async () => {
    mockApi((_r, c) =>
      c.path === "/api/bitacora/b1/versions" ? json(200, VERSIONS) : c.path.includes("/diff/") ? json(200, { from: 2, to: 3, changes: [] }) : undefined,
    )
    render(withQuery(<BitacoraVersions entry={{ ...ENTRY, canRestore: false }} />))
    await screen.findByRole("button", { name: "Ver v1" })
    expect(screen.queryByRole("button", { name: /Restaurar/ })).not.toBeInTheDocument()
  })
})
