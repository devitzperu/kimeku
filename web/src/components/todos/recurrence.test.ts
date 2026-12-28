import { describe, expect, it } from "vitest"
import { buildRRule, defaultSpec, describeRRule, parseRRule, type RecurrenceSpec, specUntil, validateRRule, validateSpec } from "./recurrence"

const spec = (patch: Partial<RecurrenceSpec>): RecurrenceSpec => ({ ...defaultSpec(), ...patch })

describe("buildRRule", () => {
  it("genera la regla mínima sin INTERVAL=1", () => {
    expect(buildRRule(spec({ freq: "DAILY" }))).toBe("FREQ=DAILY")
    expect(buildRRule(spec({ freq: "HOURLY", interval: 4 }))).toBe("FREQ=HOURLY;INTERVAL=4")
  })

  it("ordena BYDAY según la semana y solo lo usa en semanal", () => {
    expect(buildRRule(spec({ freq: "WEEKLY", interval: 2, byDay: ["FR", "MO", "WE"] }))).toBe("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE,FR")
  })

  it("BYMONTHDAY ordenado y sin duplicados; COUNT", () => {
    expect(buildRRule(spec({ freq: "MONTHLY", byMonthDay: [15, 1, 15], end: { type: "count", count: 6 } }))).toBe(
      "FREQ=MONTHLY;BYMONTHDAY=1,15;COUNT=6",
    )
  })

  it("UNTIL en formato iCal UTC al final del día", () => {
    const s = spec({ freq: "YEARLY", end: { type: "until", until: "2030-03-31" } })
    expect(buildRRule(s)).toBe("FREQ=YEARLY;UNTIL=20300331T235959Z")
    expect(specUntil(s)?.toISOString()).toBe("2030-03-31T23:59:59.000Z")
  })

  it("nunca produce partes que el servidor rechaza", () => {
    const rule = buildRRule(spec({ freq: "WEEKLY", byDay: ["MO"], end: { type: "count", count: 3 } }))
    expect(rule).not.toMatch(/BYMINUTE|BYSECOND|BYSETPOS/)
    expect(validateRRule(rule)).toBeNull()
  })

  it("lanza si la especificación no es válida", () => {
    expect(() => buildRRule(spec({ interval: 0 }))).toThrow(/intervalo/i)
  })
})

describe("validateSpec", () => {
  it("valida intervalo, COUNT y rango de fechas 1970–2100", () => {
    expect(validateSpec(spec({ interval: 1.5 }))).toHaveLength(1)
    expect(validateSpec(spec({ interval: 1001 }))).toHaveLength(1)
    expect(validateSpec(spec({ end: { type: "count", count: 0 } }))[0]).toMatch(/repeticiones/)
    expect(validateSpec(spec({ end: { type: "until", until: "2101-01-01" } }))[0]).toMatch(/1970 y 2100/)
    expect(validateSpec(spec({ end: { type: "until", until: "1969-12-31" } }))[0]).toMatch(/1970 y 2100/)
    expect(validateSpec(spec({ end: { type: "until", until: "2023-02-30" } }))[0]).toMatch(/no válida/)
    expect(validateSpec(spec({ end: { type: "until", until: "2100-12-31" } }))).toEqual([])
  })

  it("BYDAY solo en semanal y BYMONTHDAY solo en mensual (1..31)", () => {
    expect(validateSpec(spec({ freq: "DAILY", byDay: ["MO"] }))).toHaveLength(1)
    expect(validateSpec(spec({ freq: "MONTHLY", byMonthDay: [32] }))).toHaveLength(1)
    expect(validateSpec(spec({ freq: "WEEKLY", byMonthDay: [3] }))).toHaveLength(1)
  })
})

describe("validateRRule (igual que el servidor)", () => {
  it.each([
    ["FREQ=DAILY;BYMINUTE=5", /BYMINUTE/],
    ["FREQ=DAILY;BYSECOND=5", /BYSECOND/],
    ["FREQ=MONTHLY;BYSETPOS=1;BYDAY=MO", /BYSETPOS/],
    ["FREQ=MINUTELY", /mínimo: cada hora/],
    ["FREQ=SECONDLY", /mínimo: cada hora/],
    ["INTERVAL=2", /FREQ/],
    ["FREQ=DAILY;UNTIL=21010101T000000Z", /1970-2100/],
    ["FREQ=DAILY;FREQ=WEEKLY", /no válida/],
    ["FREQ=DAILY;COUNT=2;UNTIL=20300101T000000Z", /COUNT o UNTIL/],
  ])("rechaza %s", (rule, msg) => {
    expect(validateRRule(rule)).toMatch(msg)
  })

  it("acepta el prefijo RRULE: y minúsculas", () => {
    expect(validateRRule("RRULE:freq=weekly;byday=mo,tu")).toBeNull()
  })
})

describe("parseRRule / describeRRule", () => {
  it("es inversa de buildRRule", () => {
    const s = spec({ freq: "WEEKLY", interval: 3, byDay: ["MO", "TH"], end: { type: "until", until: "2031-01-15" } })
    expect(parseRRule(buildRRule(s))).toEqual(s)
  })

  it("devuelve null para reglas con partes que el editor no maneja", () => {
    expect(parseRRule("FREQ=DAILY;BYHOUR=9")).toBeNull()
    expect(describeRRule("FREQ=DAILY;BYHOUR=9")).toMatch(/personalizada/)
  })

  it("describe en español", () => {
    expect(describeRRule("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO,WE;COUNT=5")).toBe("Cada 2 semanas los lunes y miércoles, 5 veces")
    expect(describeRRule("FREQ=DAILY")).toBe("Diaria")
    expect(describeRRule(null)).toBe("Sin recurrencia")
  })
})
