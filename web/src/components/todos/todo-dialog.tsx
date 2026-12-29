import * as React from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { Loader2 } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, useClients, useProcesses, useTags } from "@/components/admin/catalog"
import { Field, FormError } from "@/components/admin/field"
import { fromLocalInput, toLocalInput } from "@/components/admin/format"
import { NativeSelect } from "@/components/admin/native-select"
import { MultiSelect } from "@/components/shared/multi-select"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { Textarea } from "@/components/ui/textarea"
import { inServerRange } from "./recurrence"
import { RecurrenceBuilder, type RecurrenceValue } from "./recurrence-builder"
import { PRIORITY_LABEL, type Todo } from "./todo-meta"

type TodoInput = Schemas["TodoInput"]

/** Crear (sin `todo`) o editar una actividad. */
export function TodoDialog({
  open,
  onOpenChange,
  todo,
  defaults,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  todo?: Todo | null
  defaults?: Partial<Pick<TodoInput, "processId" | "dueAt">>
}) {
  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent className="max-h-[90vh] max-w-2xl overflow-y-auto">
        {open && <TodoForm todo={todo ?? null} defaults={defaults} onDone={() => onOpenChange(false)} />}
      </DialogContent>
    </Dialog>
  )
}

function TodoForm({ todo, defaults, onDone }: { todo: Todo | null; defaults?: Partial<TodoInput>; onDone: () => void }) {
  const qc = useQueryClient()
  const tags = useTags()
  const processes = useProcesses()
  const [title, setTitle] = React.useState(todo?.title ?? "")
  const [description, setDescription] = React.useState(todo?.description ?? "")
  const [priority, setPriority] = React.useState(todo?.priority ?? 0)
  const [dueAt, setDueAt] = React.useState(toLocalInput(todo?.dueAt ?? defaults?.dueAt))
  const [alarmAt, setAlarmAt] = React.useState(toLocalInput(todo?.alarmAt))
  const [processId, setProcessId] = React.useState(todo?.processId ?? defaults?.processId ?? "")
  const [tagIds, setTagIds] = React.useState<string[]>(todo?.tags.map((t) => t.id) ?? [])
  const [visibleToClient, setVisibleToClient] = React.useState(todo?.visibleToClient ?? false)
  const [clientId, setClientId] = React.useState(todo?.clientId ?? "")
  const [recurrence, setRecurrence] = React.useState<RecurrenceValue>({ rrule: todo?.rrule ?? null, rruleUntil: todo?.rruleUntil ?? null, valid: true })
  const [fieldErrors, setFieldErrors] = React.useState<Record<string, string>>({})
  const clients = useClients(visibleToClient)

  const mutation = useMutation({
    mutationFn: (body: TodoInput) =>
      todo ? unwrap(api.PUT("/api/todos/{id}", { params: { path: { id: todo.id } }, body })) : unwrap(api.POST("/api/todos", { body })),
    meta: { silentError: true },
    onSuccess: (saved) => {
      void qc.invalidateQueries({ queryKey: qk.todos })
      qc.setQueryData(qk.todo(saved.id), saved)
      toast.success(todo ? "Actividad actualizada" : "Actividad creada")
      onDone()
    },
  })

  function validate(): Record<string, string> {
    const e: Record<string, string> = {}
    if (!title.trim()) e.title = "El título es obligatorio"
    const due = fromLocalInput(dueAt)
    const alarm = fromLocalInput(alarmAt)
    if (dueAt && (!due || !inServerRange(due))) e.dueAt = "La fecha debe estar entre 1970 y 2100"
    if (alarmAt && (!alarm || !inServerRange(alarm))) e.alarmAt = "La fecha debe estar entre 1970 y 2100"
    if (!recurrence.valid) e.rrule = "Revisa la recurrencia"
    if (visibleToClient && !clientId) e.clientId = "Selecciona un cliente"
    return e
  }

  function submit(ev: React.FormEvent) {
    ev.preventDefault()
    const e = validate()
    setFieldErrors(e)
    if (Object.keys(e).length) return
    mutation.mutate({
      title: title.trim(),
      description: description.trim() || null,
      priority,
      dueAt: fromLocalInput(dueAt),
      alarmAt: fromLocalInput(alarmAt),
      processId: processId || null,
      tagIds,
      visibleToClient,
      clientId: visibleToClient ? clientId || null : null,
      rrule: recurrence.rrule,
      rruleUntil: recurrence.rrule ? recurrence.rruleUntil : null,
    })
  }

  const tagOptions = (tags.data ?? []).map((t) => ({ value: t.id, label: t.name, color: t.color }))

  return (
    <form onSubmit={submit} className="space-y-4" noValidate>
      <DialogHeader>
        <DialogTitle>{todo ? "Editar actividad" : "Nueva actividad"}</DialogTitle>
        <DialogDescription>Las actividades pueden ligarse a un proceso, repetirse y avisar con una alarma.</DialogDescription>
      </DialogHeader>

      <Field id="todo-title" label="Título" error={fieldErrors.title}>
        <Input id="todo-title" value={title} onChange={(e) => setTitle(e.target.value)} maxLength={300} autoFocus aria-invalid={Boolean(fieldErrors.title)} />
      </Field>
      <Field id="todo-description" label="Descripción">
        <Textarea id="todo-description" value={description} onChange={(e) => setDescription(e.target.value)} rows={3} maxLength={10000} />
      </Field>

      <div className="grid gap-4 sm:grid-cols-3">
        <Field id="todo-priority" label="Prioridad">
          <NativeSelect id="todo-priority" value={priority} onChange={(e) => setPriority(Number(e.target.value) as Schemas["TodoPriority"])}>
            {PRIORITY_LABEL.map((l, i) => (
              <option key={l} value={i}>
                {l}
              </option>
            ))}
          </NativeSelect>
        </Field>
        <Field id="todo-due" label="Vence" error={fieldErrors.dueAt}>
          <Input id="todo-due" type="datetime-local" min="1970-01-01T00:00" max="2100-12-31T23:59" value={dueAt} onChange={(e) => setDueAt(e.target.value)} />
        </Field>
        <Field id="todo-alarm" label="Alarma" error={fieldErrors.alarmAt}>
          <Input id="todo-alarm" type="datetime-local" min="1970-01-01T00:00" max="2100-12-31T23:59" value={alarmAt} onChange={(e) => setAlarmAt(e.target.value)} />
        </Field>
      </div>

      <RecurrenceBuilder initial={todo?.rrule} onChange={setRecurrence} />

      <div className="grid gap-4 sm:grid-cols-2">
        <Field id="todo-process" label="Proceso vinculado">
          <NativeSelect id="todo-process" value={processId} onChange={(e) => setProcessId(e.target.value)} disabled={processes.isPending}>
            <option value="">Sin proceso</option>
            {(processes.data ?? []).map((p) => (
              <option key={p.id} value={p.id}>
                {p.title}
              </option>
            ))}
            {todo?.processId && !processes.data?.some((p) => p.id === todo.processId) && (
              <option value={todo.processId}>{todo.processTitle ?? "Proceso no visible"}</option>
            )}
          </NativeSelect>
        </Field>
        <Field id="todo-tags" label="Etiquetas">
          <MultiSelect id="todo-tags" options={tagOptions} selected={tagIds} onChange={setTagIds} placeholder="Sin etiquetas" />
        </Field>
      </div>

      <div className="space-y-3 rounded-md border border-border p-3">
        <div className="flex items-center gap-3">
          <Switch id="todo-visible" checked={visibleToClient} onCheckedChange={setVisibleToClient} />
          <label htmlFor="todo-visible" className="text-sm">
            Visible en el portal del cliente
          </label>
        </div>
        {visibleToClient && (
          <Field id="todo-client" label="Cliente" error={fieldErrors.clientId}>
            <NativeSelect id="todo-client" value={clientId} onChange={(e) => setClientId(e.target.value)}>
              <option value="">Selecciona un cliente…</option>
              {(clients.data ?? []).map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </NativeSelect>
          </Field>
        )}
      </div>

      {fieldErrors.rrule && <FormError message={fieldErrors.rrule} />}
      <FormError message={mutation.error ? errorMessage(mutation.error) : null} />
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onDone}>
          Cancelar
        </Button>
        <Button type="submit" disabled={mutation.isPending}>
          {mutation.isPending && <Loader2 className="animate-spin" aria-hidden />}
          {todo ? "Guardar cambios" : "Crear actividad"}
        </Button>
      </DialogFooter>
    </form>
  )
}
