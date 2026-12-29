import * as React from "react"
import { KeyRound, Plus, Trash2, X } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Textarea } from "@/components/ui/textarea"
import { browserTimeZone, CronTriggerEditor } from "./cron-trigger-editor"
import { type CronScheduleRow, type FlowNodeData, type FlowNodeType, type HeaderRow, REDACTED, validateNodeData } from "./flow-model"
import { type FlowNode, NODE_META } from "./flow-nodes"

type Patch = Partial<FlowNodeData>

interface NodePanelProps {
  node: FlowNode
  canEdit: boolean
  onChange: (patch: Patch) => void
  onDelete: () => void
  onClose: () => void
  /** Personas para asignar tareas humanas. */
  users?: { id: string; name: string }[]
}

/** Panel lateral con el formulario del nodo seleccionado (uno por tipo). */
export function NodePanel({ node, canEdit, onChange, onDelete, onClose, users = [] }: NodePanelProps) {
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
        <TypeFields type={type} data={node.data} onChange={onChange} idPrefix={formId} users={users} />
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

const ANY = "__any__"

function TypeFields({
  type,
  data,
  onChange,
  idPrefix,
  users,
}: {
  type: FlowNodeType
  data: FlowNodeData
  onChange: (p: Patch) => void
  idPrefix: string
  users: { id: string; name: string }[]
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
            onValueChange={(v) =>
              onChange(
                v === "schedule" && !(Array.isArray(data.schedules) && data.schedules.length)
                  ? { trigger: v, schedules: [{ expression: "0 9 * * 1-5", timezone: browserTimeZone() }] }
                  : { trigger: v },
              )
            }
            options={[
              { value: "manual", label: "Manual" },
              { value: "webhook", label: "Webhook" },
              { value: "schedule", label: "Programado (cron)" },
            ]}
          />
          {data.trigger === "schedule" && (
            <>
              <CronTriggerEditor
                idPrefix={idPrefix}
                value={Array.isArray(data.schedules) ? (data.schedules as CronScheduleRow[]) : []}
                onChange={(schedules) => onChange({ schedules })}
              />
              <p className="text-xs text-fg-muted">Solo se programa mientras el flujo está activo. Se ejecuta la versión vigente en cada momento.</p>
            </>
          )}
          {data.trigger === "webhook" && (
            <p className="text-xs text-fg-muted">Genera la URL y el token del webhook en «Disparadores» después de guardar el flujo.</p>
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
          <Field id={id("path")} label="Dato a comparar" hint="Empieza por input, vars, nodes o execution · ej. input.estado">
            <Input
              id={id("path")}
              value={str(data.path)}
              onChange={(e) => onChange({ path: e.target.value })}
              placeholder="input.estado"
              className="font-mono text-xs"
              spellCheck={false}
            />
          </Field>
          <div className="grid grid-cols-[130px_1fr] gap-2">
            <SelectField
              id={id("op")}
              label="Operador"
              value={str(data.op) || "eq"}
              onValueChange={(v) => onChange({ op: v })}
              options={[
                { value: "eq", label: "es igual a" },
                { value: "ne", label: "es distinto de" },
                { value: "gt", label: "es mayor que" },
                { value: "lt", label: "es menor que" },
                { value: "contains", label: "contiene" },
                { value: "exists", label: "existe" },
              ]}
            />
            {data.op !== "exists" && (
              <Field id={id("value")} label="Valor" hint='JSON o texto: 10, true, "ok"'>
                <Input id={id("value")} value={str(data.value)} onChange={(e) => onChange({ value: e.target.value })} className="font-mono text-xs" spellCheck={false} />
              </Field>
            )}
          </div>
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
          <HeadersField
            value={Array.isArray(data.headers) ? (data.headers as HeaderRow[]) : []}
            onChange={(headers) => onChange({ headers })}
            idPrefix={idPrefix}
          />
          {data.method !== "GET" && data.method !== undefined && (
            <Field id={id("body")} label="Cuerpo (JSON)" hint="Admite plantillas: {{input.valor}}">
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
          <div className="grid grid-cols-2 gap-2">
            <Field id={id("timeout")} label="Tiempo máximo (s)">
              <Input
                id={id("timeout")}
                type="number"
                min={1}
                max={30}
                value={num(data.timeoutSecs)}
                onChange={(e) => onChange({ timeoutSecs: toInt(e.target.value) })}
              />
            </Field>
            <Field id={id("retries")} label="Reintentos">
              <Input id={id("retries")} type="number" min={0} max={5} value={num(data.retries)} onChange={(e) => onChange({ retries: toInt(e.target.value) })} />
            </Field>
          </div>
        </>
      )
    case "human_task":
      return (
        <>
          <SelectField
            id={id("role")}
            label="Quién puede completarla"
            value={str(data.assigneeRole) || ANY}
            onValueChange={(v) => onChange({ assigneeRole: v === ANY ? undefined : v })}
            options={[
              { value: ANY, label: "Cualquier editor" },
              { value: "EDITOR", label: "Rol mínimo: Editor" },
              { value: "ADMIN", label: "Solo administradores" },
            ]}
          />
          <SelectField
            id={id("user")}
            label="Persona asignada (opcional)"
            value={str(data.assigneeUserId) || ANY}
            onValueChange={(v) => onChange({ assigneeUserId: v === ANY ? undefined : v })}
            options={[{ value: ANY, label: "Nadie en concreto" }, ...users.map((u) => ({ value: u.id, label: u.name }))]}
          />
          <Field id={id("instr")} label="Instrucciones">
            <Textarea
              id={id("instr")}
              value={str(data.instructions)}
              onChange={(e) => onChange({ instructions: e.target.value || undefined })}
              placeholder="Qué debe hacer la persona antes de continuar…"
              className="min-h-[100px]"
            />
          </Field>
          <Field id={id("confirm")} label="Texto del botón">
            <Input id={id("confirm")} value={str(data.confirmLabel)} onChange={(e) => onChange({ confirmLabel: e.target.value })} />
          </Field>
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

/**
 * Cabeceras de una petición HTTP. Los valores se guardan cifrados en el servidor y no se
 * vuelven a mostrar: una cabecera guardada aparece como «secreto guardado» y se conserva
 * (se reenvía `REDACTED`) salvo que se pulse «Reemplazar».
 */
export function HeadersField({ value, onChange, idPrefix }: { value: HeaderRow[]; onChange: (h: HeaderRow[]) => void; idPrefix: string }) {
  const update = (i: number, patch: Partial<HeaderRow>) => onChange(value.map((h, j) => (j === i ? { ...h, ...patch } : h)))
  return (
    <div className="space-y-2">
      <p className="text-sm font-medium">Cabeceras</p>
      <p className="font-mono text-[11px] text-fg-subtle">
        Los valores se guardan cifrados y no se vuelven a mostrar. Puedes usar plantillas: {"{{vars.token}}"}.
      </p>
      {value.length === 0 && <p className="text-xs text-fg-muted">Sin cabeceras.</p>}
      <ul className="space-y-2">
        {value.map((h, i) => (
          <li key={i} className="grid grid-cols-[1fr_1fr_auto] items-center gap-1.5">
            <Input
              id={`${idPrefix}-hn${i}`}
              aria-label={`Nombre de la cabecera ${i + 1}`}
              value={h.name}
              onChange={(e) => update(i, { name: e.target.value })}
              placeholder="Authorization"
              className="font-mono text-xs"
              disabled={h.secret}
            />
            {h.secret ? (
              <div className="flex min-w-0 items-center gap-1">
                <span className="inline-flex min-w-0 items-center gap-1 truncate text-xs text-fg-muted" title="Valor guardado cifrado">
                  <KeyRound className="h-3 w-3 shrink-0" aria-hidden />
                  secreto guardado
                </span>
                <Button
                  type="button"
                  size="sm"
                  variant="ghost"
                  className="h-7 px-2 text-xs"
                  onClick={() => update(i, { secret: false, value: "" })}
                  aria-label={`Reemplazar el valor de ${h.name || `la cabecera ${i + 1}`}`}
                >
                  Reemplazar
                </Button>
              </div>
            ) : (
              <Input
                aria-label={`Valor de la cabecera ${i + 1}`}
                value={h.value === REDACTED ? "" : h.value}
                onChange={(e) => update(i, { value: e.target.value })}
                placeholder="valor"
                className="font-mono text-xs"
                autoComplete="off"
                spellCheck={false}
              />
            )}
            <Button
              type="button"
              size="icon-sm"
              variant="ghost"
              aria-label={`Quitar cabecera ${h.name || i + 1}`}
              onClick={() => onChange(value.filter((_, j) => j !== i))}
            >
              <X className="h-3 w-3" />
            </Button>
          </li>
        ))}
      </ul>
      <Button type="button" size="sm" variant="outline" onClick={() => onChange([...value, { name: "", value: "" }])} disabled={value.length >= 30}>
        <Plus className="h-3 w-3" />
        Añadir cabecera
      </Button>
    </div>
  )
}
