/** Utilidades de fechas para formularios (`<input type="datetime-local">` ↔ RFC 3339). */

const pad = (n: number) => String(n).padStart(2, "0")

/** ISO (UTC) → valor de `datetime-local` en hora local. */
export function toLocalInput(iso: string | null | undefined): string {
  if (!iso) return ""
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return ""
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}T${pad(d.getHours())}:${pad(d.getMinutes())}`
}

/** Valor de `datetime-local` (hora local) → ISO UTC, o null si está vacío o no es válido. */
export function fromLocalInput(v: string): string | null {
  if (!v) return null
  const d = new Date(v)
  return Number.isNaN(d.getTime()) ? null : d.toISOString()
}

/** `YYYY-MM-DD` (día local) → inicio o fin de ese día en ISO UTC. */
export function dayBoundary(v: string, end: boolean): string | undefined {
  if (!v) return undefined
  const d = new Date(`${v}T${end ? "23:59:59" : "00:00:00"}`)
  return Number.isNaN(d.getTime()) ? undefined : d.toISOString()
}

/** «hace 5 min», «en 2 días»… */
export function relativeTime(iso: string | null | undefined, now = Date.now()): string {
  if (!iso) return "—"
  const diff = new Date(iso).getTime() - now
  const rtf = new Intl.RelativeTimeFormat("es", { numeric: "auto" })
  const abs = Math.abs(diff)
  const units: [Intl.RelativeTimeFormatUnit, number][] = [
    ["year", 365 * 864e5],
    ["month", 30 * 864e5],
    ["day", 864e5],
    ["hour", 36e5],
    ["minute", 6e4],
  ]
  for (const [unit, ms] of units) if (abs >= ms) return rtf.format(Math.round(diff / ms), unit)
  return "ahora"
}
