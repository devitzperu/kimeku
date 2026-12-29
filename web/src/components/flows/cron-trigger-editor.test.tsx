import * as React from "react"
import { render, screen, waitFor, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, describe, expect, it, vi } from "vitest"
import { json, mockApi, withQuery } from "@/test/api-mock"
import { CronTriggerEditor, formatInZone } from "./cron-trigger-editor"
import type { CronScheduleRow } from "./flow-model"

// jsdom no implementa scrollIntoView (lo usa cmdk al resaltar opciones).
const proto = Element.prototype as unknown as Record<string, unknown>
proto.scrollIntoView ??= () => {}

function Harness({ initial, onChange }: { initial: CronScheduleRow[]; onChange?: (rows: CronScheduleRow[]) => void }) {
  const [rows, setRows] = React.useState(initial)
  return withQuery(
    <CronTriggerEditor
      idPrefix="t"
      value={rows}
      onChange={(r) => {
        setRows(r)
        onChange?.(r)
      }}
    />,
  )
}

describe("CronTriggerEditor", () => {
  afterEach(() => vi.unstubAllGlobals())

  it("muestra las 3 próximas ejecuciones calculadas por el servidor", async () => {
    const calls = mockApi((_req, call) => {
      if (call.path === "/api/flows/cron-preview" && call.method === "POST")
        return json(200, {
          expression: "0 9 * * 1-5",
          timezone: "America/Lima",
          nextRuns: ["2026-06-01T14:00:00Z", "2026-06-02T14:00:00Z", "2026-06-03T14:00:00Z"],
        })
    })
    render(<Harness initial={[{ expression: "0 9 * * 1-5", timezone: "America/Lima" }]} />)
    const list = await screen.findByRole("list", { name: /Próximas ejecuciones de la programación 1/ })
    const items = within(list).getAllByRole("listitem")
    expect(items).toHaveLength(3)
    // Se muestran en la zona elegida (09:00 en Lima).
    expect(items[0]?.textContent).toContain("09:00")
    expect(items[0]?.querySelector("time")?.getAttribute("dateTime")).toBe("2026-06-01T14:00:00Z")
    expect(calls.find((c) => c.path === "/api/flows/cron-preview")?.body).toEqual({ expression: "0 9 * * 1-5", timezone: "America/Lima" })
  })

  it("muestra el error del servidor para una expresión no válida y permite usar un ejemplo", async () => {
    const user = userEvent.setup()
    mockApi((_req, call) => {
      if (call.path !== "/api/flows/cron-preview") return undefined
      const expr = (call.body as { expression: string }).expression
      if (expr.split(" ").length > 5)
        return json(400, { error: { code: "bad_request", message: "expresión cron demasiado frecuente: el intervalo mínimo es 1 minuto" } })
      return json(200, { expression: expr, timezone: "UTC", nextRuns: ["2026-06-01T10:00:00Z", "2026-06-01T11:00:00Z", "2026-06-01T12:00:00Z"] })
    })
    const onChange = vi.fn<(rows: CronScheduleRow[]) => void>()
    render(<Harness initial={[{ expression: "* * * * * *", timezone: "UTC" }]} onChange={onChange} />)
    expect(await screen.findByRole("alert")).toHaveTextContent(/intervalo mínimo es 1 minuto/)

    await user.click(screen.getByRole("button", { name: "Cada hora" }))
    expect(onChange.mock.lastCall?.[0]).toEqual([{ expression: "0 * * * *", timezone: "UTC" }])
    await waitFor(() => expect(screen.queryByRole("alert")).not.toBeInTheDocument())
    expect(await screen.findByRole("list", { name: /Próximas ejecuciones/ })).toBeInTheDocument()
  })

  it("añade y quita programaciones y cambia la zona horaria", async () => {
    const user = userEvent.setup()
    mockApi((_req, call) =>
      call.path === "/api/flows/cron-preview" ? json(200, { expression: "x", timezone: "UTC", nextRuns: [] }) : undefined,
    )
    const onChange = vi.fn<(rows: CronScheduleRow[]) => void>()
    render(<Harness initial={[{ expression: "0 9 * * *", timezone: "UTC" }]} onChange={onChange} />)
    // Con una sola no se puede quitar.
    expect(screen.queryByRole("button", { name: /Quitar programación/ })).not.toBeInTheDocument()
    await user.click(screen.getByRole("button", { name: /Añadir programación/ }))
    expect(onChange.mock.lastCall?.[0]).toHaveLength(2)
    expect(onChange.mock.lastCall?.[0]?.[1]).toMatchObject({ expression: "0 9 * * 1-5", timezone: "UTC" })

    // Zona horaria con búsqueda.
    const tz = screen.getAllByLabelText("Zona horaria")[1]!
    await user.click(tz)
    await user.type(await screen.findByLabelText("Buscar zona horaria"), "lima")
    await user.click(await screen.findByRole("option", { name: /America\/Lima/ }))
    expect(onChange.mock.lastCall?.[0]?.[1]?.timezone).toBe("America/Lima")

    await user.click(screen.getByRole("button", { name: "Quitar programación 1" }))
    expect(onChange.mock.lastCall?.[0]).toEqual([{ expression: "0 9 * * 1-5", timezone: "America/Lima" }])
  })

  it("formatea en la zona indicada", () => {
    expect(formatInZone("2026-06-01T14:00:00Z", "America/Lima")).toContain("09:00")
    expect(formatInZone("2026-06-01T14:00:00Z", "UTC")).toContain("14:00")
  })
})
