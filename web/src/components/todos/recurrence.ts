/**
 * Recurrencia de actividades (RRULE, RFC 5545) — subconjunto que admite la interfaz.
 *
 * El servidor (`domain/todos/recurrence.rs`) rechaza BYSECOND/BYMINUTE/BYSETPOS, frecuencias
 * menores a una hora y fechas fuera de 1970-01-01 .. 2100-12-31. Aquí se valida lo mismo antes
 * de enviar, y el constructor solo produce FREQ, INTERVAL, BYDAY, BYMONTHDAY, COUNT y UNTIL.
 */

export const FREQS = ["HOURLY", "DAILY", "WEEKLY", "MONTHLY", "YEARLY"] as const
export type Freq = (typeof FREQS)[number]

export const WEEKDAYS = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"] as const
export type Weekday = (typeof WEEKDAYS)[number]

export type RecurrenceEnd = { type: "never" } | { type: "count"; count: number } | { type: "until"; until: string }

export type RecurrenceSpec = {
  freq: Freq
  interval: number
  /** Solo semanal. */
  byDay: Weekday[]
  /** Solo mensual (1..31). */
  byMonthDay: number[]
  end: RecurrenceEnd
}

export const MAX_INTERVAL = 1000
export const MAX_COUNT = 1000
export const MAX_RRULE_LEN = 500
/** Rango admitido por el servidor (segundos desde 1970). */
export const MIN_TS = Date.UTC(1970, 0, 1, 0, 0, 0)
export const MAX_TS = Date.UTC(2100, 11, 31, 23, 59, 59)

export const FREQ_LABEL: Record<Freq, { one: string; many: string; adverb: string }> = {
  HOURLY: { one: "hora", many: "horas", adverb: "Cada hora" },
  DAILY: { one: "día", many: "días", adverb: "Diaria" },
  WEEKLY: { one: "semana", many: "semanas", adverb: "Semanal" },
  MONTHLY: { one: "mes", many: "meses", adverb: "Mensual" },
  YEARLY: { one: "año", many: "años", adverb: "Anual" },
}

export const WEEKDAY_LABEL: Record<Weekday, { short: string; long: string }> = {
  MO: { short: "L", long: "lunes" },
  TU: { short: "M", long: "martes" },
  WE: { short: "X", long: "miércoles" },
  TH: { short: "J", long: "jueves" },
  FR: { short: "V", long: "viernes" },
  SA: { short: "S", long: "sábado" },
  SU: { short: "D", long: "domingo" },
}

export function defaultSpec(freq: Freq = "WEEKLY"): RecurrenceSpec {
  return { freq, interval: 1, byDay: [], byMonthDay: [], end: { type: "never" } }
}

/** ¿Está la fecha dentro del rango que admite el servidor? */
export function inServerRange(d: Date | string): boolean {
  const t = typeof d === "string" ? Date.parse(d) : d.getTime()
  return Number.isFinite(t) && t >= MIN_TS && t <= MAX_TS
}

/** Fecha `YYYY-MM-DD` (o ISO completa) → instante UTC del final de ese día (o el instante dado). */
export function untilToDate(until: string): Date | null {
  if (/^\d{4}-\d{2}-\d{2}$/.test(until)) {
    const [y, m, d] = until.split("-").map(Number) as [number, number, number]
    const date = new Date(Date.UTC(y, m - 1, d, 23, 59, 59))
    return date.getUTCMonth() === m - 1 && date.getUTCDate() === d ? date : null
  }
  const t = Date.parse(until)
  return Number.isFinite(t) ? new Date(t) : null
}

function icalUtc(d: Date): string {
  return d.toISOString().replace(/[-:]/g, "").replace(/\.\d{3}/, "")
}

function parseIcalUtc(v: string): Date | null {
  const m = /^(\d{4})(\d{2})(\d{2})(?:T(\d{2})(\d{2})(\d{2})Z?)?$/.exec(v)
  if (!m) return null
  const [, y, mo, d, h = "23", mi = "59", s = "59"] = m
  const date = new Date(Date.UTC(+y!, +mo! - 1, +d!, +h, +mi, +s))
  return Number.isNaN(date.getTime()) ? null : date
}

/** Errores de la especificación (vacío = válida). Mensajes listos para mostrar. */
export function validateSpec(spec: RecurrenceSpec): string[] {
  const errors: string[] = []
  if (!FREQS.includes(spec.freq)) errors.push("Frecuencia no permitida (mínimo: cada hora)")
  if (!Number.isInteger(spec.interval) || spec.interval < 1 || spec.interval > MAX_INTERVAL)
    errors.push(`El intervalo debe ser un número entero entre 1 y ${MAX_INTERVAL}`)
  if (spec.byDay.some((d) => !WEEKDAYS.includes(d))) errors.push("Día de la semana no válido")
  if (spec.byDay.length > 0 && spec.freq !== "WEEKLY") errors.push("Los días de la semana solo aplican a la recurrencia semanal")
  if (spec.byMonthDay.some((d) => !Number.isInteger(d) || d < 1 || d > 31)) errors.push("Los días del mes van del 1 al 31")
  if (spec.byMonthDay.length > 0 && spec.freq !== "MONTHLY") errors.push("Los días del mes solo aplican a la recurrencia mensual")
  if (spec.end.type === "count") {
    const c = spec.end.count
    if (!Number.isInteger(c) || c < 1 || c > MAX_COUNT) errors.push(`El número de repeticiones debe estar entre 1 y ${MAX_COUNT}`)
  }
  if (spec.end.type === "until") {
    const d = untilToDate(spec.end.until)
    if (!d) errors.push("Fecha de fin no válida")
    else if (!inServerRange(d)) errors.push("La fecha de fin debe estar entre 1970 y 2100")
  }
  return errors
}

/** Construye el valor de la RRULE (sin prefijo `RRULE:`). Lanza si la especificación no es válida. */
export function buildRRule(spec: RecurrenceSpec): string {
  const errors = validateSpec(spec)
  if (errors.length) throw new Error(errors[0])
  const parts = [`FREQ=${spec.freq}`]
  if (spec.interval > 1) parts.push(`INTERVAL=${spec.interval}`)
  if (spec.freq === "WEEKLY" && spec.byDay.length) {
    const days = WEEKDAYS.filter((d) => spec.byDay.includes(d))
    parts.push(`BYDAY=${days.join(",")}`)
  }
  if (spec.freq === "MONTHLY" && spec.byMonthDay.length) {
    const days = [...new Set(spec.byMonthDay)].sort((a, b) => a - b)
    parts.push(`BYMONTHDAY=${days.join(",")}`)
  }
  if (spec.end.type === "count") parts.push(`COUNT=${spec.end.count}`)
  if (spec.end.type === "until") parts.push(`UNTIL=${icalUtc(untilToDate(spec.end.until) as Date)}`)
  return parts.join(";")
}

/** Fin de la serie (para `rruleUntil`), o null. */
export function specUntil(spec: RecurrenceSpec): Date | null {
  return spec.end.type === "until" ? untilToDate(spec.end.until) : null
}

const FORBIDDEN = ["BYSECOND", "BYMINUTE", "BYSETPOS"]
const BUILDER_PARTS = ["FREQ", "INTERVAL", "BYDAY", "BYMONTHDAY", "COUNT", "UNTIL"]

/**
 * Valida una regla en texto como lo hace el servidor (subconjunto de la interfaz).
 * Devuelve el mensaje de error o null si es válida.
 */
export function validateRRule(raw: string): string | null {
  const value = raw.trim().replace(/^RRULE:/i, "")
  if (!value) return "La regla está vacía"
  if (value.length > MAX_RRULE_LEN) return "La regla de recurrencia es demasiado larga"
  if (/[\r\n]/.test(value)) return "Solo se admite una línea RRULE"
  return parseRRuleDetailed(value).error
}

function parseRRuleDetailed(value: string): { spec: RecurrenceSpec | null; error: string | null } {
  const seen = new Map<string, string>()
  for (const raw of value.split(";")) {
    const part = raw.trim()
    if (!part) continue
    const eq = part.indexOf("=")
    if (eq <= 0) return { spec: null, error: "Regla de recurrencia no válida" }
    const k = part.slice(0, eq).trim().toUpperCase()
    const v = part.slice(eq + 1).trim().toUpperCase()
    if (!v || seen.has(k)) return { spec: null, error: "Regla de recurrencia no válida" }
    if (FORBIDDEN.includes(k)) return { spec: null, error: `La regla usa una parte no permitida (${k})` }
    if (!BUILDER_PARTS.includes(k)) return { spec: null, error: `Parte no admitida por el editor (${k})` }
    seen.set(k, v)
  }
  const freq = seen.get("FREQ")
  if (!freq) return { spec: null, error: "Falta la frecuencia (FREQ)" }
  if (freq === "SECONDLY" || freq === "MINUTELY") return { spec: null, error: "Frecuencia no permitida (mínimo: cada hora)" }
  if (!FREQS.includes(freq as Freq)) return { spec: null, error: "Frecuencia no válida" }
  if (seen.has("COUNT") && seen.has("UNTIL")) return { spec: null, error: "Usa COUNT o UNTIL, no ambos" }

  const spec = defaultSpec(freq as Freq)
  const interval = seen.get("INTERVAL")
  if (interval !== undefined) {
    if (!/^\d+$/.test(interval)) return { spec: null, error: "Intervalo no válido" }
    spec.interval = Number(interval)
  }
  const byDay = seen.get("BYDAY")
  if (byDay !== undefined) {
    const days = byDay.split(",").map((d) => d.trim())
    if (days.some((d) => !WEEKDAYS.includes(d as Weekday))) return { spec: null, error: "Día de la semana no válido" }
    spec.byDay = days as Weekday[]
  }
  const byMonthDay = seen.get("BYMONTHDAY")
  if (byMonthDay !== undefined) {
    const days = byMonthDay.split(",").map((d) => d.trim())
    if (days.some((d) => !/^\d{1,2}$/.test(d))) return { spec: null, error: "Los días del mes van del 1 al 31" }
    spec.byMonthDay = days.map(Number)
  }
  const count = seen.get("COUNT")
  if (count !== undefined) {
    if (!/^\d+$/.test(count)) return { spec: null, error: "COUNT no válido" }
    spec.end = { type: "count", count: Number(count) }
  }
  const until = seen.get("UNTIL")
  if (until !== undefined) {
    const d = parseIcalUtc(until)
    if (!d) return { spec: null, error: "Fecha de fin no válida" }
    if (!inServerRange(d)) return { spec: null, error: "La regla de recurrencia tiene fechas fuera del rango 1970-2100" }
    spec.end = { type: "until", until: d.toISOString().slice(0, 10) }
  }
  const errors = validateSpec(spec)
  return errors.length ? { spec: null, error: errors[0] ?? null } : { spec, error: null }
}

/** Interpreta una regla para editarla con el constructor; null si usa partes que el editor no maneja. */
export function parseRRule(raw: string | null | undefined): RecurrenceSpec | null {
  if (!raw) return null
  return parseRRuleDetailed(raw.trim().replace(/^RRULE:/i, "")).spec
}

/** Descripción en español, p. ej. «Cada 2 semanas los lunes y miércoles, 5 veces». */
export function describeSpec(spec: RecurrenceSpec): string {
  const f = FREQ_LABEL[spec.freq]
  let text = spec.interval === 1 ? f.adverb : `Cada ${spec.interval} ${f.many}`
  if (spec.freq === "WEEKLY" && spec.byDay.length) {
    const days = WEEKDAYS.filter((d) => spec.byDay.includes(d)).map((d) => WEEKDAY_LABEL[d].long)
    text += ` los ${joinEs(days)}`
  }
  if (spec.freq === "MONTHLY" && spec.byMonthDay.length) {
    const days = [...new Set(spec.byMonthDay)].sort((a, b) => a - b).map(String)
    text += ` el día ${joinEs(days)}`
  }
  if (spec.end.type === "count") text += `, ${spec.end.count} ${spec.end.count === 1 ? "vez" : "veces"}`
  if (spec.end.type === "until") {
    const d = untilToDate(spec.end.until)
    if (d) text += `, hasta el ${d.toLocaleDateString("es", { timeZone: "UTC", day: "numeric", month: "long", year: "numeric" })}`
  }
  return text
}

export function describeRRule(raw: string | null | undefined): string {
  if (!raw) return "Sin recurrencia"
  const spec = parseRRule(raw)
  return spec ? describeSpec(spec) : `Regla personalizada (${raw})`
}

function joinEs(items: string[]): string {
  if (items.length <= 1) return items.join("")
  return `${items.slice(0, -1).join(", ")} y ${items[items.length - 1]}`
}
