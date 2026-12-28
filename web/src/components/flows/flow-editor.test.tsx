import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, vi } from "vitest"
import { ThemeProvider } from "@/lib/theme"
import FlowEditor from "./flow-editor"
import type { FlowGraph } from "./flow-model"

const START: FlowGraph = {
  nodes: [{ id: "start_1", type: "start", position: { x: 0, y: 0 }, data: { label: "Inicio", trigger: "manual" } }],
  edges: [],
}

function renderEditor(props: Partial<React.ComponentProps<typeof FlowEditor>> = {}) {
  return render(
    <ThemeProvider>
      <div style={{ width: 1000, height: 700 }}>
        <FlowEditor initial={START} initialName="Mi flujo" canEdit {...props} />
      </div>
    </ThemeProvider>,
  )
}

describe("FlowEditor (xyflow 13)", () => {
  it("añade nodos desde la paleta y emite {nodes, edges} compatible con xyflow", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn<(g: FlowGraph) => void>()
    renderEditor({ onChange })

    await user.click(screen.getByRole("button", { name: /Condición/ }))
    await waitFor(() => expect(onChange).toHaveBeenCalled())
    const graph = onChange.mock.lastCall?.[0] as FlowGraph
    expect(graph.nodes).toHaveLength(2)
    const cond = graph.nodes.find((n) => n.type === "condition")
    expect(cond).toMatchObject({ type: "condition", data: { label: "Condición", trueLabel: "Sí", falseLabel: "No" } })
    expect(cond?.id).toMatch(/^condition_/)
    expect(cond?.position).toEqual({ x: expect.any(Number), y: expect.any(Number) })
    // Sin campos internos de React Flow en el JSON.
    for (const n of graph.nodes) expect(Object.keys(n).sort()).toEqual(["data", "id", "position", "type"])
    expect(graph.edges).toEqual([])
  })

  it("el panel lateral edita los datos del nodo seleccionado", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn<(g: FlowGraph) => void>()
    renderEditor({ onChange })
    await user.click(screen.getByRole("button", { name: /Petición HTTP/ }))
    // El nodo nuevo queda seleccionado y su formulario visible.
    const url = await screen.findByLabelText("URL")
    await user.type(url, "https://api.ejemplo.com")
    const graph = onChange.mock.lastCall?.[0] as FlowGraph
    expect(graph.nodes.find((n) => n.type === "http_request")?.data).toMatchObject({ method: "GET", url: "https://api.ejemplo.com" })
  })

  it("solo permite un nodo de inicio", () => {
    const { container } = renderEditor()
    expect(container.querySelector('[data-node-type="start"]')).toBeDisabled()
    expect(container.querySelector('[data-node-type="end"]')).toBeEnabled()
  })

  it("guarda con el nombre y el grafo actual", async () => {
    const user = userEvent.setup()
    const onSave = vi.fn<(v: FlowGraph & { name: string }) => void>()
    renderEditor({ onSave })
    await user.click(screen.getByRole("button", { name: /Fin/ }))
    // Con un inicio y un fin sin conectar solo hay avisos (no errores): se puede guardar.
    await user.click(screen.getByRole("button", { name: /Guardar/ }))
    expect(onSave).toHaveBeenCalledTimes(1)
    const saved = onSave.mock.calls[0]?.[0] as FlowGraph & { name: string }
    expect(saved.name).toBe("Mi flujo")
    expect(saved.nodes.map((n) => n.type).sort()).toEqual(["end", "start"])
  })

  it("en modo lectura no muestra la paleta ni el botón guardar", () => {
    renderEditor({ canEdit: false, onSave: vi.fn<() => void>() })
    expect(screen.queryByText("Paleta de nodos")).not.toBeInTheDocument()
    expect(screen.queryByRole("button", { name: /Guardar/ })).not.toBeInTheDocument()
  })
})
