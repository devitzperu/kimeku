import * as React from "react"
import { buildTree, useProcessList } from "@/api/processes"
import { flatten } from "@/components/processes/tree-utils"
import { MultiSelect } from "@/components/shared/multi-select"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"

const NONE = "__none__"

/** Opciones de proceso en orden de árbol, con sangría según la profundidad. */
export function useProcessOptions() {
  const list = useProcessList()
  const options = React.useMemo(() => {
    const tree = buildTree(list.data?.items ?? [])
    return flatten(tree).map((f) => ({ value: f.id, label: f.node.title, depth: f.depth }))
  }, [list.data])
  return { options, isPending: list.isPending, isError: list.isError }
}

/** Selector de un proceso. Con `allowNone`, ofrece "Ninguno" (devuelve `null`). */
export function ProcessPicker({
  id,
  value,
  onChange,
  allowNone = false,
  noneLabel = "Ninguno (raíz)",
  placeholder = "Elige un proceso",
  exclude,
  disabled,
  ariaLabel,
}: {
  id?: string
  value: string | null
  onChange: (id: string | null) => void
  allowNone?: boolean
  noneLabel?: string
  placeholder?: string
  exclude?: string
  disabled?: boolean
  ariaLabel?: string
}) {
  const { options, isPending } = useProcessOptions()
  return (
    <Select value={value ?? (allowNone ? NONE : "")} onValueChange={(v) => onChange(v === NONE ? null : v)} disabled={disabled || isPending}>
      <SelectTrigger id={id} aria-label={ariaLabel}>
        <SelectValue placeholder={isPending ? "Cargando procesos…" : placeholder} />
      </SelectTrigger>
      <SelectContent>
        {allowNone && <SelectItem value={NONE}>{noneLabel}</SelectItem>}
        {options
          .filter((o) => o.value !== exclude)
          .map((o) => (
            <SelectItem key={o.value} value={o.value}>
              <span style={{ paddingLeft: o.depth * 12 }}>{o.label}</span>
            </SelectItem>
          ))}
      </SelectContent>
    </Select>
  )
}

/** Selector de varios procesos (bitácora). */
export function ProcessMultiPicker({ id, value, onChange }: { id?: string; value: string[]; onChange: (ids: string[]) => void }) {
  const { options } = useProcessOptions()
  return (
    <MultiSelect
      id={id}
      options={options.map((o) => ({ value: o.value, label: `${"· ".repeat(o.depth)}${o.label}` }))}
      selected={value}
      onChange={onChange}
      placeholder="Vincular procesos…"
      emptyText="Sin procesos"
    />
  )
}
