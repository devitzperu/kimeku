import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, describe, expect, it, vi } from "vitest"
import { json, mockApi, withQuery } from "@/test/api-mock"
import { ProcessVersions } from "./process-versions"

const VERSIONS = {
  currentVersion: 3,
  items: [
    { version: 1, createdAt: "2026-12-01T10:00:00Z", editedByName: "Ana", note: "Primera versión" },
    { version: 2, createdAt: "2026-12-02T10:00:00Z", editedByName: "Luis" },
    { version: 3, createdAt: "2026-12-03T10:00:00Z", editedByName: "Ana" },
  ],
}

const DETAIL = {
  id: "p1",
  title: "Cierre",
  version: 4,
  canEdit: true,
  areas: [],
  clients: [],
  tags: [],
  attachments: [],
  breadcrumbs: [],
  children: [],
  codeBlocks: [],
  steps: [],
  position: 0,
  createdAt: "2026-12-01T10:00:00Z",
  updatedAt: "2026-12-04T10:00:00Z",
}

describe("ProcessVersions", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("compara por defecto las dos últimas versiones con el diff del servidor", async () => {
    const calls = mockApi((_r, c) => {
      if (c.path === "/api/processes/p1/versions") return json(200, VERSIONS)
      if (c.path === "/api/processes/p1/versions/2/diff/3")
        return json(200, { from: 2, to: 3, changes: [{ field: "title", old: "Cierre mensual", new: "Cierre" }] })
      return undefined
    })
    render(withQuery(<ProcessVersions processId="p1" canEdit />))
    expect(await screen.findByText("Cambios de v2 a v3")).toBeInTheDocument()
    expect(await screen.findByText("Cierre mensual")).toBeInTheDocument()
    expect(calls.map((c) => c.path)).toContain("/api/processes/p1/versions/2/diff/3")
  })

  it("restaurar pide confirmación, llama a POST …/versions/{v}/restore y recarga la lista", async () => {
    let restored = false
    const calls = mockApi((_r, c) => {
      if (c.path === "/api/processes/p1/versions") return json(200, restored ? { ...VERSIONS, currentVersion: 4 } : VERSIONS)
      if (c.path.includes("/diff/")) return json(200, { from: 2, to: 3, changes: [] })
      if (c.path === "/api/processes/p1/versions/1/restore" && c.method === "POST") {
        restored = true
        return json(200, DETAIL)
      }
      return undefined
    })
    const user = userEvent.setup()
    render(withQuery(<ProcessVersions processId="p1" canEdit />))
    await user.click(await screen.findByRole("button", { name: "Restaurar v1" }))
    const dialog = await screen.findByRole("dialog")
    expect(within(dialog).getByText("¿Restaurar la versión 1?")).toBeInTheDocument()
    expect(calls.some((c) => c.path.endsWith("/restore"))).toBe(false)
    await user.click(within(dialog).getByRole("button", { name: "Restaurar" }))
    await waitFor(() => expect(calls.filter((c) => c.path === "/api/processes/p1/versions/1/restore")).toHaveLength(1))
    await waitFor(() => expect(screen.getByText("Versiones · actual v4")).toBeInTheDocument())
    // La versión vigente no ofrece restaurar.
    expect(screen.queryByRole("button", { name: "Restaurar v3" })).toBeInTheDocument()
  })

  it("sin permiso de edición no ofrece restaurar", async () => {
    mockApi((_r, c) => (c.path === "/api/processes/p1/versions" ? json(200, VERSIONS) : c.path.includes("/diff/") ? json(200, { from: 2, to: 3, changes: [] }) : undefined))
    render(withQuery(<ProcessVersions processId="p1" canEdit={false} />))
    await screen.findByText("Versiones · actual v3")
    expect(screen.queryByRole("button", { name: /Restaurar/ })).not.toBeInTheDocument()
  })
})
