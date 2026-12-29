import { fireEvent, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it, type Mock, vi } from "vitest"
import { RecurrenceBuilder, type RecurrenceValue } from "./recurrence-builder"

type OnChange = (v: RecurrenceValue) => void
const last = (fn: Mock<OnChange>) => fn.mock.calls.at(-1)?.[0] as RecurrenceValue

describe("RecurrenceBuilder", () => {
  it("sin recurrencia emite rrule null", () => {
    const onChange = vi.fn<OnChange>()
    render(<RecurrenceBuilder initial={null} onChange={onChange} />)
    expect(last(onChange)).toEqual({ rrule: null, rruleUntil: null, valid: true })
  })

  it("construye una regla semanal con días, intervalo y COUNT", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn<OnChange>()
    render(<RecurrenceBuilder initial={null} onChange={onChange} />)
    await user.click(screen.getByRole("switch", { name: "Repetir actividad" }))
    expect(last(onChange).rrule).toBe("FREQ=WEEKLY")

    fireEvent.change(screen.getByLabelText("Cada"), { target: { value: "2" } })
    await user.click(screen.getByRole("button", { name: "viernes" }))
    await user.click(screen.getByRole("button", { name: "lunes" }))
    fireEvent.change(screen.getByLabelText("Termina"), { target: { value: "count" } })
    fireEvent.change(screen.getByLabelText("Número de repeticiones"), { target: { value: "4" } })

    expect(last(onChange)).toEqual({ rrule: "FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,FR;COUNT=4", rruleUntil: null, valid: true })
    expect(screen.getByTestId("rrule-summary")).toHaveTextContent("Cada 2 semanas los lunes y viernes, 4 veces")
  })

  it("marca como inválida una fecha de fin fuera de 1970–2100 y muestra el error", async () => {
    const user = userEvent.setup()
    const onChange = vi.fn<OnChange>()
    render(<RecurrenceBuilder initial="FREQ=DAILY" onChange={onChange} />)
    fireEvent.change(screen.getByLabelText("Termina"), { target: { value: "until" } })
    fireEvent.change(screen.getByLabelText("Fecha de fin"), { target: { value: "2150-01-01" } })
    expect(last(onChange)).toEqual({ rrule: null, rruleUntil: null, valid: false })
    expect(screen.getByRole("alert")).toHaveTextContent("entre 1970 y 2100")

    fireEvent.change(screen.getByLabelText("Fecha de fin"), { target: { value: "2030-06-30" } })
    expect(last(onChange)).toEqual({ rrule: "FREQ=DAILY;UNTIL=20300630T235959Z", rruleUntil: "2030-06-30T23:59:59.000Z", valid: true })
    await user.click(screen.getByRole("switch", { name: "Repetir actividad" }))
    expect(last(onChange).rrule).toBeNull()
  })

  it("intervalo 0 es inválido", () => {
    const onChange = vi.fn<OnChange>()
    render(<RecurrenceBuilder initial="FREQ=MONTHLY;BYMONTHDAY=1" onChange={onChange} />)
    fireEvent.change(screen.getByLabelText("Cada"), { target: { value: "0" } })
    expect(last(onChange).valid).toBe(false)
  })

  it("conserva una regla que el editor no sabe representar", () => {
    const onChange = vi.fn<OnChange>()
    render(<RecurrenceBuilder initial="FREQ=DAILY;BYHOUR=9" onChange={onChange} />)
    expect(last(onChange)).toEqual({ rrule: "FREQ=DAILY;BYHOUR=9", rruleUntil: null, valid: true })
    expect(screen.getByText(/Regla personalizada/)).toBeInTheDocument()
  })
})
