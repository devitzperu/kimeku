import { cn } from "@/lib/utils"

export const TAG_COLORS = ["#6b7280", "#ef4444", "#f97316", "#eab308", "#22c55e", "#14b8a6", "#3b82f6", "#6366f1", "#a855f7", "#ec4899"]

export const isHexColor = (c: string) => /^#[0-9a-fA-F]{6}$/.test(c)

/** Paleta de colores + selector libre (#RRGGBB, el formato que exige el servidor). */
export function ColorPicker({ value, onChange, id }: { value: string; onChange: (c: string) => void; id?: string }) {
  return (
    <fieldset className="flex flex-wrap items-center gap-2">
      <legend className="sr-only">Color</legend>
      {TAG_COLORS.map((c) => (
        <label key={c} className="cursor-pointer">
          <input type="radio" name="tag-color" value={c} checked={value.toLowerCase() === c} onChange={() => onChange(c)} className="peer sr-only" aria-label={c} />
          <span
            aria-hidden
            className={cn(
              "block h-6 w-6 rounded-full border-2 transition-transform hover:scale-110 peer-focus-visible:ring-2 peer-focus-visible:ring-accent",
              value.toLowerCase() === c ? "border-fg" : "border-transparent",
            )}
            style={{ backgroundColor: c }}
          />
        </label>
      ))}
      <input
        id={id}
        type="color"
        value={isHexColor(value) ? value : "#6b7280"}
        onChange={(e) => onChange(e.target.value.toLowerCase())}
        className="h-7 w-10 cursor-pointer rounded border border-border bg-transparent"
        aria-label="Color personalizado"
      />
      <code className="font-mono text-xs text-fg-muted">{value}</code>
    </fieldset>
  )
}

export function TagChip({ name, color, className }: { name: string; color: string; className?: string }) {
  return (
    <span className={cn("inline-flex items-center gap-1 rounded-xs border border-border px-1.5 py-0.5 text-[11px]", className)}>
      <span className="h-2 w-2 rounded-full" style={{ backgroundColor: color }} aria-hidden />
      {name}
    </span>
  )
}
