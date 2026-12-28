import * as React from "react"
import { Repeat } from "lucide-react"
import { NativeSelect } from "@/components/admin/native-select"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Switch } from "@/components/ui/switch"
import { cn } from "@/lib/utils"
import {
  buildRRule,
  defaultSpec,
  describeSpec,
  type Freq,
  FREQ_LABEL,
  FREQS,
  parseRRule,
  type RecurrenceSpec,
  specUntil,
  validateSpec,
  WEEKDAY_LABEL,
  WEEKDAYS,
} from "./recurrence"

export type RecurrenceValue = { rrule: string | null; rruleUntil: string | null; valid: boolean }

/**
 * Constructor visual de recurrencia. Emite la RRULE resultante (o null si no se repite) y si
 * es válida; el formulario no debe enviarse con `valid: false`.
 */
export function RecurrenceBuilder({
  initial,
  onChange,
}: {
  initial: string | null | undefined
  onChange: (v: RecurrenceValue) => void
}) {
  const parsed = React.useMemo(() => parseRRule(initial), [initial])
  const [enabled, setEnabled] = React.useState(Boolean(initial))
  const [spec, setSpec] = React.useState<RecurrenceSpec>(parsed ?? defaultSpec())
  // Una regla que el editor no sabe representar se conserva tal cual hasta que se edite.
  const [keepRaw, setKeepRaw] = React.useState(Boolean(initial && !parsed))
  const [countText, setCountText] = React.useState(spec.end.type === "count" ? String(spec.end.count) : "10")

  const errors = enabled && !keepRaw ? validateSpec(spec) : []
  const emit = React.useEffectEvent((v: RecurrenceValue) => onChange(v))

  React.useEffect(() => {
    if (!enabled) return emit({ rrule: null, rruleUntil: null, valid: true })
    if (keepRaw) return emit({ rrule: initial ?? null, rruleUntil: null, valid: true })
    const errs = validateSpec(spec)
    if (errs.length) return emit({ rrule: null, rruleUntil: null, valid: false })
    emit({ rrule: buildRRule(spec), rruleUntil: specUntil(spec)?.toISOString() ?? null, valid: true })
  }, [enabled, keepRaw, spec, initial])

  const update = (patch: Partial<RecurrenceSpec>) => setSpec((s) => ({ ...s, ...patch }))

  function setFreq(freq: Freq) {
    setSpec((s) => ({ ...s, freq, byDay: freq === "WEEKLY" ? s.byDay : [], byMonthDay: freq === "MONTHLY" ? s.byMonthDay : [] }))
  }

  return (
    <fieldset aria-labelledby="rr-legend" className="space-y-3 rounded-md border border-border p-3">
      <div className="flex items-center gap-2">
        <Repeat className="h-4 w-4 text-fg-muted" aria-hidden />
        <span id="rr-legend" className="text-sm font-medium">Recurrencia</span>
        <Switch className="ml-auto" checked={enabled} onCheckedChange={setEnabled} aria-label="Repetir actividad" />
      </div>

      {enabled && keepRaw && (
        <div className="space-y-2 text-xs">
          <p className="text-fg-muted">
            Regla personalizada: <code className="font-mono">{initial}</code>
          </p>
          <Button type="button" variant="outline" size="sm" onClick={() => setKeepRaw(false)}>
            Reemplazar con el editor
          </Button>
        </div>
      )}

      {enabled && !keepRaw && (
        <div className="space-y-3">
          <div className="grid grid-cols-[auto_6rem_1fr] items-center gap-2">
            <Label htmlFor="rr-interval" className="text-xs">
              Cada
            </Label>
            <Input
              id="rr-interval"
              type="number"
              inputMode="numeric"
              min={1}
              max={1000}
              value={Number.isNaN(spec.interval) ? "" : spec.interval}
              onChange={(e) => update({ interval: e.target.value === "" ? Number.NaN : Number(e.target.value) })}
            />
            <NativeSelect aria-label="Frecuencia" value={spec.freq} onChange={(e) => setFreq(e.target.value as Freq)}>
              {FREQS.map((f) => (
                <option key={f} value={f}>
                  {spec.interval === 1 ? FREQ_LABEL[f].one : FREQ_LABEL[f].many}
                </option>
              ))}
            </NativeSelect>
          </div>

          {spec.freq === "WEEKLY" && (
            <fieldset className="space-y-1.5">
              <legend className="text-xs text-fg-muted">Días</legend>
              <div className="flex gap-1">
                {WEEKDAYS.map((d) => {
                  const on = spec.byDay.includes(d)
                  return (
                    <button
                      key={d}
                      type="button"
                      aria-pressed={on}
                      aria-label={WEEKDAY_LABEL[d].long}
                      onClick={() => update({ byDay: on ? spec.byDay.filter((x) => x !== d) : [...spec.byDay, d] })}
                      className={cn(
                        "h-8 w-8 rounded-full border text-xs font-medium transition-colors",
                        on ? "border-accent bg-accent text-accent-fg" : "border-border hover:bg-muted",
                      )}
                    >
                      {WEEKDAY_LABEL[d].short}
                    </button>
                  )
                })}
              </div>
            </fieldset>
          )}

          {spec.freq === "MONTHLY" && (
            <div className="space-y-1.5">
              <Label htmlFor="rr-monthdays" className="text-xs">
                Días del mes (separados por comas, opcional)
              </Label>
              <Input
                id="rr-monthdays"
                placeholder="p. ej. 1, 15"
                defaultValue={spec.byMonthDay.join(", ")}
                onChange={(e) =>
                  update({
                    byMonthDay: e.target.value
                      .split(",")
                      .map((x) => x.trim())
                      .filter(Boolean)
                      .map(Number),
                  })
                }
              />
            </div>
          )}

          <div className="space-y-1.5">
            <Label htmlFor="rr-end" className="text-xs">
              Termina
            </Label>
            <div className="flex flex-wrap items-center gap-2">
              <NativeSelect
                id="rr-end"
                className="w-40"
                value={spec.end.type}
                onChange={(e) => {
                  const t = e.target.value
                  if (t === "never") update({ end: { type: "never" } })
                  if (t === "count") update({ end: { type: "count", count: Number(countText) } })
                  if (t === "until") update({ end: { type: "until", until: new Date(Date.now() + 30 * 864e5).toISOString().slice(0, 10) } })
                }}
              >
                <option value="never">Nunca</option>
                <option value="count">Tras N veces</option>
                <option value="until">En una fecha</option>
              </NativeSelect>
              {spec.end.type === "count" && (
                <Input
                  aria-label="Número de repeticiones"
                  type="number"
                  min={1}
                  max={1000}
                  className="w-24"
                  value={countText}
                  onChange={(e) => {
                    setCountText(e.target.value)
                    update({ end: { type: "count", count: e.target.value === "" ? Number.NaN : Number(e.target.value) } })
                  }}
                />
              )}
              {spec.end.type === "until" && (
                <Input
                  aria-label="Fecha de fin"
                  type="date"
                  min="1970-01-01"
                  max="2100-12-31"
                  className="w-44"
                  value={spec.end.until}
                  onChange={(e) => update({ end: { type: "until", until: e.target.value } })}
                />
              )}
            </div>
          </div>

          {errors.length > 0 ? (
            <ul role="alert" className="space-y-0.5 text-xs text-danger">
              {errors.map((e) => (
                <li key={e}>{e}</li>
              ))}
            </ul>
          ) : (
            <p className="text-xs text-fg-muted" data-testid="rrule-summary">
              {describeSpec(spec)} · <code className="font-mono text-[10px]">{buildRRule(spec)}</code>
            </p>
          )}
        </div>
      )}
    </fieldset>
  )
}
