import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { QueryClient, QueryClientProvider } from "@tanstack/react-query"
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest"
import { meQueryKey } from "@/api/auth"
import { setCsrfToken } from "@/api/client"
import { ApiKeysPage, scopeAllowedForRole, SCOPES } from "./api-keys"

const SECRET = "kmk_live_abcdef0123456789SECRET"

function me(role: string) {
  return { id: "u1", email: "ana@example.com", name: "Ana", role, orgId: "o1", areas: [], authMethod: "session", clientId: null, csrfToken: "tok" }
}

function json(status: number, body: unknown) {
  return new Response(JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } })
}

function renderPage(role: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } })
  qc.setQueryData(meQueryKey, me(role))
  return render(
    <QueryClientProvider client={qc}>
      <ApiKeysPage />
    </QueryClientProvider>,
  )
}

describe("API keys", () => {
  let keys: Record<string, unknown>[]
  let posted: unknown

  beforeEach(() => {
    keys = []
    posted = null
    setCsrfToken("tok")
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const req = input instanceof Request ? input : new Request(input, init)
        const path = new URL(req.url).pathname
        if (path === "/api/api-keys" && req.method === "GET") return json(200, keys)
        if (path === "/api/api-keys" && req.method === "POST") {
          posted = await req.json()
          const view = {
            id: "k1",
            name: (posted as { name: string }).name,
            prefix: "kmk_live_ab",
            scopes: (posted as { scopes: string[] }).scopes,
            userId: "u1",
            userName: "Ana",
            legacy: false,
            createdAt: new Date().toISOString(),
            expiresAt: null,
            lastUsedAt: null,
            revokedAt: null,
          }
          keys = [view]
          return json(201, { ...view, key: SECRET })
        }
        return json(404, { error: { code: "not_found", message: "No encontrado" } })
      }),
    )
  })
  afterEach(() => vi.unstubAllGlobals())

  it("limita los scopes según el rol (igual que el servidor)", () => {
    expect(SCOPES.filter((s) => scopeAllowedForRole(s.id, "VIEWER")).every((s) => s.id.startsWith("read:"))).toBe(true)
    expect(scopeAllowedForRole("admin", "EDITOR")).toBe(false)
    expect(scopeAllowedForRole("execute:flows", "EDITOR")).toBe(true)
    expect(scopeAllowedForRole("admin", "ADMIN")).toBe(true)
    expect(scopeAllowedForRole("read:todos", "CLIENT")).toBe(false)
  })

  it("un VIEWER solo ve casillas de lectura", async () => {
    const user = userEvent.setup()
    renderPage("VIEWER")
    await screen.findByText("Sin API keys")
    await user.click(screen.getByRole("button", { name: /Nueva API key/ }))
    const dialog = await screen.findByRole("dialog")
    const boxes = within(dialog).getAllByRole("checkbox")
    expect(boxes.length).toBe(SCOPES.filter((s) => s.id.startsWith("read:")).length)
    expect(within(dialog).queryByText("write:todos")).not.toBeInTheDocument()
    expect(within(dialog).queryByText("admin")).not.toBeInTheDocument()
  })

  it("al crearla muestra la clave UNA sola vez", async () => {
    const user = userEvent.setup()
    renderPage("EDITOR")
    await screen.findByText("Sin API keys")
    await user.click(screen.getByRole("button", { name: /Nueva API key/ }))
    const dialog = await screen.findByRole("dialog")

    // Validación local: sin scopes no se envía.
    await user.type(within(dialog).getByLabelText("Nombre"), "ERP")
    await user.click(within(dialog).getByRole("button", { name: "Crear" }))
    expect(within(dialog).getByRole("alert")).toHaveTextContent("al menos un scope")
    expect(posted).toBeNull()

    await user.click(within(dialog).getByRole("checkbox", { name: /read:todos/ }))
    await user.click(within(dialog).getByRole("checkbox", { name: /write:todos/ }))
    await user.click(within(dialog).getByRole("button", { name: "Crear" }))

    expect(await within(dialog).findByTestId("secret-value")).toHaveTextContent(SECRET)
    expect(posted).toEqual({ name: "ERP", scopes: ["read:todos", "write:todos"], expiresAt: null })

    await user.click(within(dialog).getByRole("button", { name: "Listo" }))
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument())
    // La lista muestra la clave por su prefijo, nunca el secreto completo.
    expect(await screen.findByText("ERP")).toBeInTheDocument()
    expect(screen.queryByText(SECRET)).not.toBeInTheDocument()
    expect(document.body.textContent).not.toContain(SECRET)

    // Abrir de nuevo el diálogo no recupera la clave.
    await user.click(screen.getByRole("button", { name: /Nueva API key/ }))
    expect(within(await screen.findByRole("dialog")).queryByTestId("secret-value")).not.toBeInTheDocument()
  })
})
