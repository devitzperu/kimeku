/**
 * Editor de disparadores cron del flow (panel del nodo de inicio): expresión de 5 campos,
 * zona horaria (IANA) y vista previa de las 3 próximas ejecuciones calculada en el servidor
 * (`POST /api/flows/cron-preview`), que también valida la expresión.
 */
import * as React from "react"
import { Command as CommandPrimitive } from "cmdk"
import { Check, ChevronsUpDown, Plus, Trash2 } from "lucide-react"
import { useCronPreview } from "@/api/flows"
import { errorMessage } from "@/api/query"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover"
import { cn } from "@/lib/utils"
import { type CronScheduleRow, MAX_CRON_TRIGGERS } from "./flow-model"

/** Ejemplos rápidos de expresiones. */
export const CRON_PRESETS = [
  { label: "Cada hora", expression: "0 * * * *" },
  { label: "Cada día 09:00", expression: "0 9 * * *" },
  { label: "Lun-vie 09:00", expression: "0 9 * * 1-5" },
  { label: "Lunes 08:00", expression: "0 8 * * 1" },
  { label: "Día 1 de cada mes", expression: "0 9 1 * *" },
]

const FALLBACK_ZONES = ["UTC", "America/Lima", "America/Bogota", "America/Mexico_City", "America/Santiago", "America/Argentina/Buenos_Aires", "America/New_York", "Europe/Madrid"]

/** Zonas horarias IANA del navegador (con `UTC` primero). */
export function timeZones(): string[] {
  let zones: string[] = []
  try {
    zones = (Intl as unknown as { supportedValuesOf?: (k: string) => string[] }).supportedValuesOf?.("timeZone") ?? []
  } catch {
    zones = []
  }
  const all = new Set(["UTC", ...(zones.length ? zones : FALLBACK_ZONES)])
  return [...all]
}

/** Zona horaria del navegador (para la primera programación). */
export function browserTimeZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC"
  } catch {
    return "UTC"
  }
}

/** Formatea un instante en una zona horaria, p. ej. "lun 5 ene, 09:00". */
export function formatInZone(iso: string, timeZone: string): string {
  const d = new Date(iso)
  if (Number.isNaN(d.getTime())) return iso
  try {
    return new Intl.DateTimeFormat("es", { timeZone, weekday: "short", day: "numeric", month: "short", year: "numeric", hour: "2-digit", minute: "2-digit" }).format(d)
  } catch {
    return d.toISOString()
  }
}

interface CronTriggerEditorProps {
  value: CronScheduleRow[]
  onChange: (rows: CronScheduleRow[]) => void
  disabled?: boolean
  idPrefix: string
}

export function CronTriggerEditor({ value, onChange, disabled, idPrefix }: CronTriggerEditorProps) {
  const zones = React.useMemo(() => timeZones(), [])
  const update = (i: number, patch: Partial<CronScheduleRow>) => onChange(value.map((r, j) => (j === i ? { ...r, ...patch } : r)))
  const remove = (i: number) => onChange(value.filter((_, j) => j !== i))
  const add = () => onChange([...value, { expression: "0 9 * * 1-5", timezone: value.at(-1)?.timezone ?? browserTimeZone() }])

  return (
    <div className="space-y-3">
      {value.map((row, i) => (
        <CronRow
          key={i}
          index={i}
          row={row}
          zones={zones}
          idPrefix={`${idPrefix}-cron-${i}`}
          disabled={disabled}
          onChange={(p) => update(i, p)}
          onRemove={value.length > 1 ? () => remove(i) : undefined}
        />
      ))}
      {!disabled && value.length < MAX_CRON_TRIGGERS && (
        <Button type="button" variant="outline" size="sm" onClick={add}>
          <Plus className="h-3.5 w-3.5" aria-hidden />
          Añadir programación
        </Button>
      )}
    </div>
  )
}

/** Valor que se estabiliza tras `ms` sin cambios (para no consultar en cada tecla). */
function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = React.useState(value)
  React.useEffect(() => {
    const t = setTimeout(() => setV(value), ms)
    return () => clearTimeout(t)
  }, [value, ms])
  return v
}

function CronRow({
  index,
  row,
  zones,
  idPrefix,
  disabled,
  onChange,
  onRemove,
}: {
  index: number
  row: CronScheduleRow
  zones: string[]
  idPrefix: string
  disabled?: boolean
  onChange: (p: Partial<CronScheduleRow>) => void
  onRemove?: () => void
}) {
  const expression = useDebounced(row.expression, 400)
  const timezone = row.timezone || "UTC"
  const preview = useCronPreview(expression, timezone)
  const n = index + 1
  return (
    <fieldset className="space-y-2 rounded-md border border-border p-3" aria-label={`Programación ${n}`}>
      <div className="flex items-end gap-2">
        <div className="min-w-0 flex-1 space-y-1.5">
          <Label htmlFor={`${idPrefix}-expr`}>Expresión cron</Label>
          <Input
            id={`${idPrefix}-expr`}
            value={row.expression}
            onChange={(e) => onChange({ expression: e.target.value })}
            placeholder="0 9 * * 1-5"
            className="font-mono"
            spellCheck={false}
            maxLength={120}
          />
        </div>
        {onRemove && !disabled && (
          <Button type="button" size="icon-sm" variant="ghost" className="text-danger" onClick={onRemove} aria-label={`Quitar programación ${n}`}>
            <Trash2 className="h-3.5 w-3.5" />
          </Button>
        )}
      </div>
      <p className="font-mono text-[11px] text-fg-subtle">min hora día mes día-semana · mínimo cada minuto</p>
      {!disabled && (
        <div className="flex flex-wrap gap-1">
          {CRON_PRESETS.map((p) => (
            <button
              key={p.expression}
              type="button"
              onClick={() => onChange({ expression: p.expression })}
              className={cn(
                "rounded-sm border border-border px-1.5 py-0.5 text-[11px] text-fg-muted hover:border-border-strong hover:text-fg",
                row.expression.trim() === p.expression && "border-accent text-accent",
              )}
            >
              {p.label}
            </button>
          ))}
        </div>
      )}
      <div className="space-y-1.5">
        <Label htmlFor={`${idPrefix}-tz`}>Zona horaria</Label>
        <TimezoneSelect id={`${idPrefix}-tz`} value={timezone} zones={zones} onChange={(tz) => onChange({ timezone: tz })} disabled={disabled} />
      </div>
      <div aria-live="polite" className="text-xs">
        {!expression.trim() ? null : preview.isPending ? (
          <p className="text-fg-subtle">Calculando próximas ejecuciones…</p>
        ) : preview.isError ? (
          <p role="alert" className="text-danger">
            {errorMessage(preview.error)}
          </p>
        ) : (
          <div>
            <p className="text-fg-muted">Próximas ejecuciones ({timezone}):</p>
            <ul className="mt-1 space-y-0.5 font-mono text-[11px]" aria-label={`Próximas ejecuciones de la programación ${n}`}>
              {preview.data.nextRuns.map((r) => (
                <li key={r}>
                  <time dateTime={r}>{formatInZone(r, timezone)}</time>
                </li>
              ))}
            </ul>
          </div>
        )}
      </div>
    </fieldset>
  )
}

/** Selector de zona horaria con búsqueda (~400 zonas IANA). */
export function TimezoneSelect({
  id,
  value,
  zones,
  onChange,
  disabled,
}: {
  id: string
  value: string
  zones: string[]
  onChange: (tz: string) => void
  disabled?: boolean
}) {
  const [open, setOpen] = React.useState(false)
  const [query, setQuery] = React.useState("")
  const q = query.trim().toLowerCase().replace(/\s+/g, "_")
  const filtered = (q ? zones.filter((z) => z.toLowerCase().includes(q)) : zones).slice(0, 200)
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button id={id} type="button" variant="outline" aria-haspopup="listbox" aria-expanded={open} disabled={disabled} className="w-full justify-between font-normal">
          <span className="truncate font-mono text-xs">{value}</span>
          <ChevronsUpDown className="ml-2 h-4 w-4 shrink-0 opacity-50" aria-hidden />
        </Button>
      </PopoverTrigger>
      <PopoverContent className="w-[var(--radix-popover-trigger-width)] p-0" align="start">
        <CommandPrimitive className="flex flex-col" shouldFilter={false}>
          <div className="border-b border-border px-3">
            <CommandPrimitive.Input
              placeholder="Buscar zona (p. ej. Lima)…"
              aria-label="Buscar zona horaria"
              value={query}
              onValueChange={setQuery}
              className="h-9 w-full bg-transparent text-sm placeholder:text-fg-subtle focus:outline-none"
            />
          </div>
          <CommandPrimitive.List className="max-h-64 overflow-y-auto p-1">
            {filtered.length === 0 && <p className="py-6 text-center text-xs text-fg-muted">Sin resultados</p>}
            {filtered.map((z) => (
              <CommandPrimitive.Item
                key={z}
                value={z}
                onSelect={() => {
                  onChange(z)
                  setOpen(false)
                  setQuery("")
                }}
                className="flex cursor-pointer items-center gap-2 rounded-sm px-2 py-1.5 font-mono text-xs data-[selected=true]:bg-muted"
              >
                <Check className={cn("h-3 w-3", z === value ? "opacity-100" : "opacity-0")} aria-hidden />
                {z}
              </CommandPrimitive.Item>
            ))}
          </CommandPrimitive.List>
        </CommandPrimitive>
      </PopoverContent>
    </Popover>
  )
}
