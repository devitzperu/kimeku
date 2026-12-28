/**
 * Pasos estructurados de un proceso (`ProcessStep` del servidor): tipo, título, descripción,
 * responsable (rol libre o persona), entradas/salidas y criterio de terminado.
 */
import * as React from "react"
import { ArrowDown, ArrowUp, CheckCircle2, Plus, Trash2, User } from "lucide-react"
import type { ProcessStep, StepKind } from "@/api/processes"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Textarea } from "@/components/ui/textarea"

export const STEP_KINDS: { value: StepKind; label: string }[] = [
  { value: "manual", label: "Manual" },
  { value: "review", label: "Revisión" },
  { value: "approval", label: "Aprobación" },
  { value: "automated", label: "Automático" },
  { value: "note", label: "Nota" },
]
const KIND_LABEL = Object.fromEntries(STEP_KINDS.map((k) => [k.value, k.label])) as Record<StepKind, string>

export const newStep = (): ProcessStep => ({ id: `s_${crypto.randomUUID().slice(0, 12)}`, kind: "manual", title: "", inputs: [], outputs: [] })

/** Quita campos vacíos antes de enviar (el servidor valida longitudes y el id). */
const opt = (s: string | null | undefined) => (s && s.trim() ? s.trim() : null)
const list = (l: string[] | undefined) => (l ?? []).map((x) => x.trim()).filter(Boolean)

export function cleanSteps(steps: ProcessStep[]): ProcessStep[] {
  return steps.map((s) => ({
    id: s.id,
    kind: s.kind,
    title: s.title.trim(),
    description: opt(s.description),
    responsibleRole: opt(s.responsibleRole),
    responsibleUserId: opt(s.responsibleUserId),
    inputs: list(s.inputs),
    outputs: list(s.outputs),
    doneCriteria: opt(s.doneCriteria),
  }))
}

export function validateSteps(steps: ProcessStep[]): string | null {
  for (const [i, s] of steps.entries()) if (!s.title.trim()) return `El paso ${i + 1} no tiene título`
  return null
}

type UserOpt = { id: string; name: string }

export function StepsView({ steps, users = [] }: { steps: ProcessStep[]; users?: UserOpt[] }) {
  if (steps.length === 0) return <p className="text-sm text-fg-subtle italic">Sin pasos definidos</p>
  const userName = (id?: string | null) => (id ? (users.find((u) => u.id === id)?.name ?? "Persona") : null)
  return (
    <ol className="space-y-2" aria-label="Pasos">
      {steps.map((s, i) => (
        <li key={s.id} className="rounded-md border border-border bg-elevated p-3">
          <div className="flex flex-wrap items-center gap-2">
            <span className="font-mono text-[11px] text-fg-subtle">{String(i + 1).padStart(2, "0")}</span>
            <span className="text-sm font-medium">{s.title}</span>
            <Badge variant={s.kind === "approval" ? "warning" : s.kind === "automated" ? "info" : s.kind === "note" ? "outline" : "default"}>
              {KIND_LABEL[s.kind]}
            </Badge>
            {(s.responsibleRole || s.responsibleUserId) && (
              <span className="ml-auto inline-flex items-center gap-1 text-xs text-fg-muted">
                <User className="h-3 w-3" aria-hidden />
                {[userName(s.responsibleUserId), s.responsibleRole].filter(Boolean).join(" · ")}
              </span>
            )}
          </div>
          {s.description && <p className="mt-2 whitespace-pre-wrap text-sm text-fg-muted">{s.description}</p>}
          {((s.inputs?.length ?? 0) > 0 || (s.outputs?.length ?? 0) > 0) && (
            <div className="mt-2 grid gap-2 text-xs sm:grid-cols-2">
              {(s.inputs?.length ?? 0) > 0 && (
                <div>
                  <p className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">Entradas</p>
                  <ul className="list-disc pl-4">{s.inputs!.map((x, j) => <li key={j}>{x}</li>)}</ul>
                </div>
              )}
              {(s.outputs?.length ?? 0) > 0 && (
                <div>
                  <p className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">Salidas</p>
                  <ul className="list-disc pl-4">{s.outputs!.map((x, j) => <li key={j}>{x}</li>)}</ul>
                </div>
              )}
            </div>
          )}
          {s.doneCriteria && (
            <p className="mt-2 inline-flex items-start gap-1.5 text-xs text-success">
              <CheckCircle2 className="mt-0.5 h-3 w-3 shrink-0" aria-hidden />
              <span>{s.doneCriteria}</span>
            </p>
          )}
        </li>
      ))}
    </ol>
  )
}

const NO_USER = "__none__"

export function StepsEditor({ steps, onChange, users = [] }: { steps: ProcessStep[]; onChange: (s: ProcessStep[]) => void; users?: UserOpt[] }) {
  const update = (i: number, patch: Partial<ProcessStep>) => onChange(steps.map((s, j) => (j === i ? { ...s, ...patch } : s)))
  const move = (i: number, d: -1 | 1) => {
    const j = i + d
    if (j < 0 || j >= steps.length) return
    const copy = steps.slice()
    ;[copy[i], copy[j]] = [copy[j]!, copy[i]!]
    onChange(copy)
  }
  return (
    <div className="space-y-3">
      {steps.length === 0 && <p className="text-sm text-fg-muted">Sin pasos. Añade el primero para describir el paso a paso.</p>}
      <ol className="space-y-3">
        {steps.map((s, i) => (
          <StepRow
            key={s.id}
            index={i}
            step={s}
            total={steps.length}
            users={users}
            onChange={(p) => update(i, p)}
            onMove={(d) => move(i, d)}
            onRemove={() => onChange(steps.filter((_, j) => j !== i))}
          />
        ))}
      </ol>
      <Button type="button" variant="outline" size="sm" onClick={() => onChange([...steps, newStep()])} disabled={steps.length >= 200}>
        <Plus className="h-3.5 w-3.5" aria-hidden />
        Añadir paso
      </Button>
    </div>
  )
}

function StepRow({
  index,
  step,
  total,
  users,
  onChange,
  onMove,
  onRemove,
}: {
  index: number
  step: ProcessStep
  total: number
  users: UserOpt[]
  onChange: (p: Partial<ProcessStep>) => void
  onMove: (d: -1 | 1) => void
  onRemove: () => void
}) {
  const id = React.useId()
  const n = index + 1
  return (
    <li className="space-y-3 rounded-md border border-border bg-elevated p-3" aria-label={`Paso ${n}`}>
      <div className="flex items-center gap-2">
        <span className="font-mono text-[11px] text-fg-subtle">{String(n).padStart(2, "0")}</span>
        <Input
          aria-label={`Título del paso ${n}`}
          value={step.title}
          onChange={(e) => onChange({ title: e.target.value })}
          placeholder="Qué se hace en este paso"
          maxLength={200}
          className="flex-1"
        />
        <Select value={step.kind} onValueChange={(v) => onChange({ kind: v as StepKind })}>
          <SelectTrigger className="w-36" aria-label={`Tipo del paso ${n}`}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {STEP_KINDS.map((k) => (
              <SelectItem key={k.value} value={k.value}>
                {k.label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <Button type="button" variant="ghost" size="icon-sm" onClick={() => onMove(-1)} disabled={index === 0} aria-label={`Subir paso ${n}`}>
          <ArrowUp className="h-3 w-3" />
        </Button>
        <Button type="button" variant="ghost" size="icon-sm" onClick={() => onMove(1)} disabled={index === total - 1} aria-label={`Bajar paso ${n}`}>
          <ArrowDown className="h-3 w-3" />
        </Button>
        <Button type="button" variant="ghost" size="icon-sm" className="text-danger" onClick={onRemove} aria-label={`Quitar paso ${n}`}>
          <Trash2 className="h-3 w-3" />
        </Button>
      </div>
      <div className="space-y-1.5">
        <Label htmlFor={`${id}-desc`}>Descripción</Label>
        <Textarea id={`${id}-desc`} value={step.description ?? ""} onChange={(e) => onChange({ description: e.target.value })} className="min-h-[60px]" />
      </div>
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="space-y-1.5">
          <Label htmlFor={`${id}-role`}>Rol o puesto responsable</Label>
          <Input id={`${id}-role`} value={step.responsibleRole ?? ""} onChange={(e) => onChange({ responsibleRole: e.target.value })} placeholder="p. ej. Contabilidad" maxLength={100} />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor={`${id}-user`}>Persona responsable</Label>
          <Select value={step.responsibleUserId ?? NO_USER} onValueChange={(v) => onChange({ responsibleUserId: v === NO_USER ? null : v })}>
            <SelectTrigger id={`${id}-user`}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={NO_USER}>Sin asignar</SelectItem>
              {users.map((u) => (
                <SelectItem key={u.id} value={u.id}>
                  {u.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>
        <div className="space-y-1.5">
          <Label htmlFor={`${id}-in`}>Entradas (una por línea)</Label>
          <Textarea id={`${id}-in`} value={(step.inputs ?? []).join("\n")} onChange={(e) => onChange({ inputs: e.target.value.split("\n") })} className="min-h-[60px]" />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor={`${id}-out`}>Salidas (una por línea)</Label>
          <Textarea id={`${id}-out`} value={(step.outputs ?? []).join("\n")} onChange={(e) => onChange({ outputs: e.target.value.split("\n") })} className="min-h-[60px]" />
        </div>
      </div>
      <div className="space-y-1.5">
        <Label htmlFor={`${id}-done`}>Criterio de terminado</Label>
        <Input id={`${id}-done`} value={step.doneCriteria ?? ""} onChange={(e) => onChange({ doneCriteria: e.target.value })} maxLength={2000} placeholder="Cómo se sabe que el paso está hecho" />
      </div>
    </li>
  )
}
