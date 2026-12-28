import * as React from "react"
import { Plus, Trash2, X } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Textarea } from "@/components/ui/textarea"
import { type FlowNodeData, type FlowNodeType, validateNodeData } from "./flow-model"
import { type FlowNode, NODE_META } from "./flow-nodes"

type Patch = Partial<FlowNodeData>

interface NodePanelProps {
  node: FlowNode
  canEdit: boolean
  onChange: (patch: Patch) => void
  onDelete: () => void
  onClose: () => void
}

/** Panel lateral con el formulario del nodo seleccionado (uno por tipo). */
export function NodePanel({ node, canEdit, onChange, onDelete, onClose }: NodePanelProps) {
  const type = node.type
  const meta = NODE_META[type]
  const Icon = meta.icon
  const errors = validateNodeData(type, node.data)
  const formId = React.useId()

  return (
    <section className="rounded-lg border border-border bg-elevated p-4 space-y-4" aria-labelledby={`${formId}-title`}>
      <header className="flex items-center gap-2">
        <div
          className="flex h-7 w-7 items-center justify-center rounded-md"
          style={{ background: `color-mix(in oklch, ${meta.color} 18%, transparent)`, color: meta.color }}
          aria-hidden
        >
          <Icon className="h-3.5 w-3.5" />
        </div>
        <div className="min-w-0 flex-1">
          <h3 id={`${formId}-title`} className="text-sm font-medium">
            {meta.label}
          </h3>
          <p className="truncate font-mono text-[10px] text-fg-subtle">{node.id}</p>
        </div>
        {canEdit && (
          <Button size="icon-sm" variant="ghost" onClick={onDelete} className="text-danger" aria-label="Eliminar nodo">
            <Trash2 className="h-3.5 w-3.5" />
          </Button>
        )}
        <Button size="icon-sm" variant="ghost" onClick={onClose} aria-label="Cerrar panel">
          <X className="h-3.5 w-3.5" />
        </Button>
      </header>

      <fieldset disabled={!canEdit} className="space-y-4">
        <Field id={`${formId}-label`} label="Etiqueta">
          <Input
            id={`${formId}-label`}
            value={str(node.data.label)}
            onChange={(e) => onChange({ label: e.target.value })}
            maxLength={120}
          />
        </Field>
        <TypeFields type={type} data={node.data} onChange={onChange} idPrefix={formId} />
        {type !== "note" && (
          <Field id={`${formId}-desc`} label="Notas internas">
            <Textarea
              id={`${formId}-desc`}
              value={str(node.data.description)}
              onChange={(e) => onChange({ description: e.target.value || undefined })}
              placeholder="Para quien mantenga este flujo…"
              className="min-h-[60px]"
            />
          </Field>
        )}
      </fieldset>

      {errors.length > 0 && (
        <ul role="alert" className="space-y-1 rounded-md border border-danger/30 bg-danger-subtle px-3 py-2 text-xs text-danger">
          {errors.map((e) => (
            <li key={e}>{e}</li>
          ))}
        </ul>
      )}
    </section>
  )
}

function str(v: unknown): string {
  return typeof v === "string" ? v : ""
}
function num(v: unknown): string {
  return typeof v === "number" && Number.isFinite(v) ? String(v) : ""
}
const toInt = (s: string) => (s.trim() === "" ? undefined : Math.trunc(Number(s)))

function Field({ id, label, hint, children }: { id: string; label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div className="space-y-1.5">
      <Label htmlFor={id}>{label}</Label>
      {children}
      {hint && <p className="font-mono text-[11px] text-fg-subtle">{hint}</p>}
    </div>
  )
}

function SelectField({
  id,
  label,
  value,
  onValueChange,
  options,
}: {
  id: string
  label: string
  value: string
  onValueChange: (v: string) => void
  options: { value: string; label: string }[]
}) {
  return (
    <Field id={id} label={label}>
      <Select value={value} onValueChange={onValueChange}>
        <SelectTrigger id={id}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          {options.map((o) => (
            <SelectItem key={o.value} value={o.value}>
              {o.label}
            </SelectItem>
          ))}
        </SelectContent>
      </Select>
    </Field>
  )
}

function TypeFields({
  type,
  data,
  onChange,
  idPrefix,
}: {
  type: FlowNodeType
  data: FlowNodeData
  onChange: (p: Patch) => void
  idPrefix: string
}) {
  const id = (s: string) => `${idPrefix}-${s}`
  switch (type) {
    case "start":
      return (
        <>
          <SelectField
            id={id("trigger")}
            label="Disparador"
            value={str(data.trigger) || "manual"}
            onValueChange={(v) => onChange({ trigger: v })}
            options={[
              { value: "manual", label: "Manual" },
              { value: "webhook", label: "Webhook" },
              { value: "schedule", label: "Programado (cron)" },
            ]}
          />
          {data.trigger === "schedule" && (
            <Field id={id("cron")} label="Expresión cron" hint="min hora día mes día-semana · ej. 0 9 * * 1-5">
              <Input id={id("cron")} value={str(data.cron)} onChange={(e) => onChange({ cron: e.target.value })} className="font-mono" />
            </Field>
          )}
          {data.trigger === "webhook" && (
            <p className="text-xs text-fg-muted">La URL y el token del webhook se generan al guardar el flujo.</p>
          )}
        </>
      )
    case "end":
      return (
        <Field id={id("output")} label="Resultado (JSON)">
          <Textarea
            id={id("output")}
            value={str(data.output)}
            onChange={(e) => onChange({ output: e.target.value || undefined })}
            placeholder='{"status": "ok"}'
            className="min-h-[90px] font-mono text-xs"
            spellCheck={false}
          />
        </Field>
      )
    case "set":
      return <AssignmentsField value={Array.isArray(data.assignments) ? (data.assignments as Assignment[]) : []} onChange={(a) => onChange({ assignments: a })} idPrefix={idPrefix} />
    case "condition":
      return (
        <>
          <Field id={id("expr")} label="Expresión" hint="Variables: input, prev, vars">
            <Textarea
              id={id("expr")}
              value={str(data.expression)}
              onChange={(e) => onChange({ expression: e.target.value })}
              placeholder="input.status == 'ok'"
              className="font-mono text-xs"
              spellCheck={false}
            />
          </Field>
          <div className="grid grid-cols-2 gap-2">
            <Field id={id("t")} label="Rama verdadera">
              <Input id={id("t")} value={str(data.trueLabel)} onChange={(e) => onChange({ trueLabel: e.target.value })} />
            </Field>
            <Field id={id("f")} label="Rama falsa">
              <Input id={id("f")} value={str(data.falseLabel)} onChange={(e) => onChange({ falseLabel: e.target.value })} />
            </Field>
          </div>
        </>
      )
    case "delay":
      return (
        <div className="grid grid-cols-2 gap-2">
          <Field id={id("amount")} label="Cantidad">
            <Input
              id={id("amount")}
              type="number"
              min={0}
              value={num(data.amount)}
              onChange={(e) => onChange({ amount: toInt(e.target.value) })}
            />
          </Field>
          <SelectField
            id={id("unit")}
            label="Unidad"
            value={str(data.unit) || "seconds"}
            onValueChange={(v) => onChange({ unit: v })}
            options={[
              { value: "seconds", label: "Segundos" },
              { value: "minutes", label: "Minutos" },
              { value: "hours", label: "Horas" },
              { value: "days", label: "Días" },
            ]}
          />
        </div>
      )
    case "http_request":
      return (
        <>
          <div className="grid grid-cols-[110px_1fr] gap-2">
            <SelectField
              id={id("method")}
              label="Método"
              value={str(data.method) || "GET"}
              onValueChange={(v) => onChange({ method: v })}
              options={["GET", "POST", "PUT", "PATCH", "DELETE"].map((m) => ({ value: m, label: m }))}
            />
            <Field id={id("url")} label="URL">
              <Input
                id={id("url")}
                value={str(data.url)}
                onChange={(e) => onChange({ url: e.target.value })}
                placeholder="https://api.ejemplo.com/recurso"
                inputMode="url"
              />
            </Field>
          </div>
          <Field id={id("headers")} label="Cabeceras (JSON)" hint="Los secretos van en la configuración de integraciones, no aquí.">
            <Textarea
              id={id("headers")}
              value={str(data.headers)}
              onChange={(e) => onChange({ headers: e.target.value || undefined })}
              placeholder='{"Accept": "application/json"}'
              className="font-mono text-xs"
              spellCheck={false}
            />
          </Field>
          {data.method !== "GET" && data.method !== undefined && (
            <Field id={id("body")} label="Cuerpo">
              <Textarea
                id={id("body")}
                value={str(data.body)}
                onChange={(e) => onChange({ body: e.target.value || undefined })}
                placeholder='{"clave": "{{input.valor}}"}'
                className="min-h-[90px] font-mono text-xs"
                spellCheck={false}
              />
            </Field>
          )}
          <Field id={id("timeout")} label="Tiempo máximo (segundos)">
            <Input
              id={id("timeout")}
              type="number"
              min={1}
              max={600}
              value={num(data.timeoutSeconds)}
              onChange={(e) => onChange({ timeoutSeconds: toInt(e.target.value) })}
            />
          </Field>
        </>
      )
    case "human_task":
      return (
        <>
          <Field id={id("assignee")} label="Responsable (persona o rol)">
            <Input
              id={id("assignee")}
              value={str(data.assignee)}
              onChange={(e) => onChange({ assignee: e.target.value || undefined })}
              placeholder="correo@empresa.com o EDITOR"
            />
          </Field>
          <Field id={id("instr")} label="Instrucciones">
            <Textarea
              id={id("instr")}
              value={str(data.instructions)}
              onChange={(e) => onChange({ instructions: e.target.value || undefined })}
              placeholder="Qué debe hacer la persona antes de continuar…"
              className="min-h-[100px]"
            />
          </Field>
          <div className="grid grid-cols-2 gap-2">
            <Field id={id("confirm")} label="Texto del botón">
              <Input id={id("confirm")} value={str(data.confirmLabel)} onChange={(e) => onChange({ confirmLabel: e.target.value })} />
            </Field>
            <Field id={id("due")} label="Plazo (horas)">
              <Input
                id={id("due")}
                type="number"
                min={0}
                value={num(data.dueInHours)}
                onChange={(e) => onChange({ dueInHours: toInt(e.target.value) })}
              />
            </Field>
          </div>
        </>
      )
    case "note":
      return (
        <Field id={id("text")} label="Texto">
          <Textarea id={id("text")} value={str(data.text)} onChange={(e) => onChange({ text: e.target.value })} className="min-h-[120px]" />
        </Field>
      )
  }
}

type Assignment = { key: string; value: string }

function AssignmentsField({
  value,
  onChange,
  idPrefix,
}: {
  value: Assignment[]
  onChange: (a: Assignment[]) => void
  idPrefix: string
}) {
  const update = (i: number, patch: Partial<Assignment>) => onChange(value.map((a, j) => (j === i ? { ...a, ...patch } : a)))
  return (
    <div className="space-y-2">
      <p className="text-sm font-medium">Variables</p>
      {value.length === 0 && <p className="text-xs text-fg-muted">Sin variables todavía.</p>}
      <ul className="space-y-2">
        {value.map((a, i) => (
          <li key={i} className="grid grid-cols-[1fr_1fr_auto] gap-1.5">
            <Input
              aria-label={`Nombre de la variable ${i + 1}`}
              id={`${idPrefix}-k${i}`}
              value={a.key}
              onChange={(e) => update(i, { key: e.target.value })}
              placeholder="nombre"
              className="font-mono text-xs"
            />
            <Input
              aria-label={`Valor de la variable ${i + 1}`}
              value={a.value}
              onChange={(e) => update(i, { value: e.target.value })}
              placeholder="{{input.x}}"
              className="font-mono text-xs"
            />
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              aria-label={`Quitar variable ${a.key || i + 1}`}
              onClick={() => onChange(value.filter((_, j) => j !== i))}
            >
              <X className="h-3 w-3" />
            </Button>
          </li>
        ))}
      </ul>
      <Button type="button" size="sm" variant="outline" onClick={() => onChange([...value, { key: "", value: "" }])}>
        <Plus className="h-3 w-3" />
        Añadir variable
      </Button>
    </div>
  )
}
