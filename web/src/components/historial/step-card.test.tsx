import { render, screen, waitFor } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, describe, expect, it, vi } from "vitest"
import { type HistorialStep, type StepOp, useHistorialActions } from "@/api/historial"
import { json, mockApi, withQuery } from "@/test/api-mock"
import { StepCard, stepActions } from "./step-card"

const step = (over: Partial<HistorialStep> = {}): HistorialStep => ({
  id: "st1",
  position: 0,
  processId: "p2",
  processTitle: "Revisar facturas",
  status: "PENDING",
  attachments: [],
  comments: [],
  ...over,
})

const noop = () => undefined

describe("StepCard", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("ofrece las transiciones válidas según el estado", () => {
    expect(stepActions("PENDING")).toEqual(["start", "skip"])
    expect(stepActions("IN_PROGRESS")).toEqual(["finish", "skip"])
    expect(stepActions("COMPLETED")).toEqual([])
    expect(stepActions("SKIPPED")).toEqual([])
  })

  it("iniciar envía las notas escritas y las limpia al terminar bien", async () => {
    const user = userEvent.setup()
    const onTransition = vi.fn<(op: StepOp, notes: string) => Promise<boolean>>(async () => true)
    render(<StepCard step={step()} index={0} canAct canComment onTransition={onTransition} onComment={noop} onAttach={noop} />)
    expect(screen.queryByRole("button", { name: "Terminar" })).not.toBeInTheDocument()
    await user.type(screen.getByLabelText("Notas del paso 1"), "Empiezo hoy")
    await user.click(screen.getByRole("button", { name: "Iniciar" }))
    expect(onTransition).toHaveBeenCalledWith("start", "Empiezo hoy")
    await waitFor(() => expect(screen.getByLabelText("Notas del paso 1")).toHaveValue(""))
  })

  it("si la transición falla, conserva las notas", async () => {
    const user = userEvent.setup()
    render(<StepCard step={step({ status: "IN_PROGRESS" })} index={0} canAct canComment onTransition={async () => false} onComment={noop} onAttach={noop} />)
    await user.type(screen.getByLabelText("Notas del paso 1"), "Listo")
    await user.click(screen.getByRole("button", { name: "Terminar" }))
    expect(screen.getByLabelText("Notas del paso 1")).toHaveValue("Listo")
  })

  it("un paso «(sin acceso)» se muestra deshabilitado y sin acciones", () => {
    render(<StepCard step={step({ processTitle: "(sin acceso)" })} index={1} canAct canComment onTransition={noop} onComment={noop} onAttach={noop} />)
    const li = screen.getByRole("listitem", { name: /Paso 2: \(sin acceso\)/ })
    expect(li).toHaveAttribute("data-hidden", "true")
    expect(screen.queryByRole("button", { name: "Iniciar" })).not.toBeInTheDocument()
    expect(screen.queryByRole("button", { name: /comentario/ })).not.toBeInTheDocument()
  })

  it("sin permiso para avanzar (no es el dueño) no hay botones de transición", () => {
    render(<StepCard step={step()} index={0} canAct={false} canComment={false} onTransition={noop} onComment={noop} onAttach={noop} />)
    expect(screen.queryByRole("button", { name: "Iniciar" })).not.toBeInTheDocument()
  })
})

function Harness() {
  const { step: mutation } = useHistorialActions("h1")
  return (
    <div>
      <button type="button" onClick={() => mutation.mutate({ stepId: "st1", op: "start", notes: " nota " })}>
        start
      </button>
      <button type="button" onClick={() => mutation.mutate({ stepId: "st1", op: "finish" })}>
        finish
      </button>
      <button type="button" onClick={() => mutation.mutate({ stepId: "st1", op: "skip", notes: "no aplica" })}>
        skip
      </button>
    </div>
  )
}

describe("useHistorialActions", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("cada transición de paso llama a su endpoint con las notas", async () => {
    const calls = mockApi((_r, c) => (c.path.startsWith("/api/historial/steps/st1/") ? json(200, { id: "h1", steps: [] }) : undefined))
    const user = userEvent.setup()
    render(withQuery(<Harness />))
    await user.click(screen.getByRole("button", { name: "start" }))
    await user.click(screen.getByRole("button", { name: "finish" }))
    await user.click(screen.getByRole("button", { name: "skip" }))
    await waitFor(() => expect(calls.filter((c) => c.method === "POST")).toHaveLength(3))
    expect(calls.filter((c) => c.method === "POST").map((c) => [c.path, c.body])).toEqual([
      ["/api/historial/steps/st1/start", { notes: "nota" }],
      ["/api/historial/steps/st1/finish", { notes: null }],
      ["/api/historial/steps/st1/skip", { notes: "no aplica" }],
    ])
  })
})
