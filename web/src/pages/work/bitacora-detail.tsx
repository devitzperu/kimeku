import * as React from "react"
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router"
import { Eye, Loader2, Pencil, RotateCcw, Save, Trash2 } from "lucide-react"
import {
  type BitacoraDetail,
  type BitacoraVersionRef,
  useBitacora,
  useBitacoraActivity,
  useBitacoraDiff,
  useBitacoraVersion,
  useBitacoraVersions,
  useCreateBitacora,
  useDeleteBitacora,
  useRestoreBitacoraVersion,
  useUpdateBitacora,
} from "@/api/bitacora"
import { errorMessage } from "@/api/query"
import { ActivityTimeline } from "@/components/activity/activity-timeline"
import type { UploadedFile } from "@/components/shared/file-upload"
import { MarkdownEditor } from "@/components/shared/lazy"
import { MarkdownView } from "@/components/shared/markdown-view"
import { AttachmentList, AttachmentsEditor } from "@/components/work/attachments"
import { BackLink, ConfirmDialog, EmptyLine, ErrorBlock, fmtDate, LoadingBlock, Section } from "@/components/work/common"
import { ProcessMultiPicker } from "@/components/work/process-picker"
import { DiffViewer } from "@/components/versions/diff-viewer"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"

const LABELS: Record<string, string> = { title: "Título", description: "Contenido", processIds: "Procesos", attachments: "Adjuntos", authorId: "Autor" }

// ── Formulario (crear y editar) ─────────────────────────────────────────

type FormValue = { title: string; description: string; processIds: string[]; added: UploadedFile[]; removed: string[]; note: string }

function BitacoraForm({
  initial,
  existing,
  pending,
  error,
  submitLabel,
  showNote,
  onSubmit,
  onCancel,
}: {
  initial: FormValue
  existing: BitacoraDetail["attachments"]
  pending: boolean
  error: string | null
  submitLabel: string
  showNote: boolean
  onSubmit: (v: FormValue) => void
  onCancel: () => void
}) {
  const [v, setV] = React.useState(initial)
  const [localError, setLocalError] = React.useState<string | null>(null)
  const set = <K extends keyof FormValue>(k: K, val: FormValue[K]) => setV((s) => ({ ...s, [k]: val }))
  return (
    <form
      className="space-y-6"
      noValidate
      onSubmit={(e) => {
        e.preventDefault()
        if (!v.title.trim()) return setLocalError("El título es obligatorio")
        setLocalError(null)
        onSubmit({ ...v, title: v.title.trim() })
      }}
    >
      <div className="space-y-1.5">
        <Label htmlFor="bf-title">Título</Label>
        <Input id="bf-title" value={v.title} onChange={(e) => set("title", e.target.value)} maxLength={200} autoFocus />
      </div>
      <div className="space-y-1.5">
        <Label htmlFor="bf-processes">Procesos vinculados</Label>
        <ProcessMultiPicker id="bf-processes" value={v.processIds} onChange={(ids) => set("processIds", ids)} />
      </div>
      <Section title="Contenido">
        <MarkdownEditor value={v.description} onChange={(d) => set("description", d)} ariaLabel="Contenido de la entrada" placeholder="Qué pasó, qué se decidió, qué se aprendió…" />
      </Section>
      <Section title="Adjuntos">
        <AttachmentsEditor existing={existing} removed={v.removed} onRemovedChange={(r) => set("removed", r)} added={v.added} onAddedChange={(a) => set("added", a)} />
      </Section>
      {showNote && (
        <div className="space-y-1.5">
          <Label htmlFor="bf-note">Nota del cambio (opcional)</Label>
          <Input id="bf-note" value={v.note} onChange={(e) => set("note", e.target.value)} maxLength={500} />
        </div>
      )}
      {(localError || error) && (
        <p role="alert" className="rounded-md border border-danger/30 bg-danger-subtle px-3 py-2 text-xs text-danger">
          {localError ?? error}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" onClick={onCancel} disabled={pending}>
          Cancelar
        </Button>
        <Button type="submit" disabled={pending}>
          {pending ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <Save className="h-3.5 w-3.5" aria-hidden />}
          {submitLabel}
        </Button>
      </div>
    </form>
  )
}

export function BitacoraNewPage() {
  const { processId } = useSearch({ from: "/_app/bitacora/nueva" })
  const navigate = useNavigate()
  const create = useCreateBitacora()
  return (
    <div className="space-y-6 animate-fade-in">
      <BackLink to="/bitacora" label="Bitácora" />
      <h1 className="text-2xl font-semibold tracking-tight">Nueva entrada de bitácora</h1>
      <BitacoraForm
        initial={{ title: "", description: "", processIds: processId ? [processId] : [], added: [], removed: [], note: "" }}
        existing={[]}
        pending={create.isPending}
        error={create.isError ? errorMessage(create.error) : null}
        submitLabel="Crear entrada"
        showNote={false}
        onCancel={() => void navigate({ to: "/bitacora", search: {} })}
        onSubmit={(v) =>
          create.mutate(
            { title: v.title, description: v.description || null, processIds: v.processIds, fileIds: v.added.map((f) => f.id) },
            { onSuccess: (b) => void navigate({ to: "/bitacora/$id", params: { id: b.id } }) },
          )
        }
      />
    </div>
  )
}

// ── Detalle ─────────────────────────────────────────────────────────────

export function BitacoraPage() {
  const { id } = useParams({ from: "/_app/bitacora/$id" })
  const navigate = useNavigate()
  const entry = useBitacora(id)
  const update = useUpdateBitacora(id)
  const remove = useDeleteBitacora()
  const [tab, setTab] = React.useState("contenido")
  const [editing, setEditing] = React.useState(false)
  const [deleting, setDeleting] = React.useState(false)

  if (entry.isPending)
    return (
      <div className="space-y-6">
        <BackLink to="/bitacora" label="Bitácora" />
        <LoadingBlock rows={6} />
      </div>
    )
  if (entry.isError)
    return (
      <div className="space-y-6">
        <BackLink to="/bitacora" label="Bitácora" />
        <ErrorBlock error={entry.error} onRetry={() => void entry.refetch()} />
      </div>
    )
  const b = entry.data
  // Capacidades calculadas por el servidor con `can()`.
  const { canEdit, canDelete } = b

  return (
    <div className="space-y-6 animate-fade-in">
      <BackLink to="/bitacora" label="Bitácora" />
      <div className="flex flex-col gap-4 border-b border-border pb-6 md:flex-row md:items-end md:justify-between">
        <div className="min-w-0 space-y-2">
          <p className="font-mono text-[10px] uppercase tracking-widest text-fg-subtle">
            ◆ Bitácora · v{b.version} · {b.authorName ?? "—"} · {fmtDate(b.updatedAt)}
          </p>
          <h1 className="text-2xl font-semibold tracking-tight md:text-3xl">{b.title}</h1>
          {b.processes.length > 0 && (
            <div className="flex flex-wrap gap-1">
              {b.processes.map((p) => (
                <Link key={p.id} to="/procesos/$id" params={{ id: p.id }}>
                  <Badge variant="outline" className="hover:text-accent">
                    {p.title}
                  </Badge>
                </Link>
              ))}
            </div>
          )}
        </div>
        <div className="flex gap-2">
          {canEdit && !editing && (
            <Button
              size="sm"
              onClick={() => {
                setTab("contenido")
                setEditing(true)
              }}
            >
              <Pencil className="h-3.5 w-3.5" aria-hidden />
              Editar
            </Button>
          )}
          {canDelete && (
            <Button size="icon-sm" variant="ghost" className="text-danger" onClick={() => setDeleting(true)} aria-label="Eliminar entrada">
              <Trash2 className="h-3.5 w-3.5" />
            </Button>
          )}
        </div>
      </div>

      <Tabs value={tab} onValueChange={setTab}>
        <TabsList>
          <TabsTrigger value="contenido">Contenido</TabsTrigger>
          <TabsTrigger value="versiones">Versiones · {b.versionsCount}</TabsTrigger>
          <TabsTrigger value="actividad">Actividad</TabsTrigger>
        </TabsList>
        <TabsContent value="contenido" className="pt-6">
          {editing ? (
            <BitacoraForm
              key={b.version}
              initial={{ title: b.title, description: b.description ?? "", processIds: b.processes.map((p) => p.id), added: [], removed: [], note: "" }}
              existing={b.attachments}
              pending={update.isPending}
              error={update.isError ? errorMessage(update.error) : null}
              submitLabel="Guardar versión"
              showNote
              onCancel={() => setEditing(false)}
              onSubmit={(v) =>
                update.mutate(
                  {
                    title: v.title,
                    description: v.description,
                    processIds: v.processIds,
                    addFileIds: v.added.map((f) => f.id),
                    removeFileIds: v.removed,
                    note: v.note.trim() || null,
                  },
                  { onSuccess: () => setEditing(false) },
                )
              }
            />
          ) : (
            <div className="grid gap-8 lg:grid-cols-[1fr_300px]">
              <MarkdownView source={b.description} />
              <Section title="Adjuntos">
                <AttachmentList items={b.attachments} />
              </Section>
            </div>
          )}
        </TabsContent>
        <TabsContent value="versiones" className="pt-6">
          {tab === "versiones" && <BitacoraVersions entry={b} />}
        </TabsContent>
        <TabsContent value="actividad" className="pt-6">
          {tab === "actividad" && <BitacoraActivity id={b.id} />}
        </TabsContent>
      </Tabs>

      <ConfirmDialog
        open={deleting}
        onOpenChange={setDeleting}
        title="¿Eliminar esta entrada?"
        description="Se elimina la entrada con sus versiones. La actividad queda en el registro de auditoría."
        confirmLabel="Eliminar"
        destructive
        pending={remove.isPending}
        onConfirm={() => remove.mutate(b.id, { onSuccess: () => void navigate({ to: "/bitacora", search: {} }) })}
      />
    </div>
  )
}

function BitacoraActivity({ id }: { id: string }) {
  const { timeline } = useBitacoraActivity(id)
  return <ActivityTimeline {...timeline} diff={{ labels: LABELS, textFields: ["description"] }} />
}

const CURRENT = "current"

const toRef = (v: string): BitacoraVersionRef => (v === CURRENT ? CURRENT : Number(v))

/** Valor legible de un campo del diff: títulos de procesos y nombres de adjuntos en lugar de ids. */
function displayValue(field: string, value: unknown, titles: Map<string, string>): unknown {
  if (field === "processIds" && Array.isArray(value)) return value.map((id) => titles.get(String(id)) ?? String(id))
  if (field === "attachments" && Array.isArray(value))
    return value.map((a) => (a && typeof a === "object" && "originalName" in a ? String((a as { originalName: unknown }).originalName) : a))
  return value
}

export function BitacoraVersions({ entry }: { entry: BitacoraDetail }) {
  const versions = useBitacoraVersions(entry.id)
  const restore = useRestoreBitacoraVersion(entry.id)
  const items = React.useMemo(() => (versions.data ?? []).toSorted((a, b) => b.version - a.version), [versions.data])
  const [from, setFrom] = React.useState<string | null>(null)
  const [to, setTo] = React.useState<string>(CURRENT)
  const [viewing, setViewing] = React.useState<number | null>(null)
  const [restoring, setRestoring] = React.useState<number | null>(null)
  // Por defecto: de la última versión guardada a la actual.
  const effectiveFrom = from ?? (items[0] ? String(items[0].version) : CURRENT)
  const diff = useBitacoraDiff(entry.id, items.length > 0 ? toRef(effectiveFrom) : null, items.length > 0 ? toRef(to) : null)
  const viewed = useBitacoraVersion(entry.id, viewing)
  const titles = React.useMemo(() => new Map(entry.processes.map((p) => [p.id, p.title])), [entry.processes])
  const { before, after } = React.useMemo(() => {
    const b: Record<string, unknown> = {}
    const a: Record<string, unknown> = {}
    for (const c of diff.data?.changes ?? []) {
      b[c.field] = displayValue(c.field, c.old, titles)
      a[c.field] = displayValue(c.field, c.new, titles)
    }
    return { before: b, after: a }
  }, [diff.data, titles])

  if (versions.isPending) return <LoadingBlock />
  if (versions.isError) return <ErrorBlock error={versions.error} onRetry={() => void versions.refetch()} />
  if (items.length === 0) return <EmptyLine>Sin versiones anteriores: la entrada no se ha editado.</EmptyLine>

  const options = [{ value: CURRENT, label: `Actual (v${entry.version})` }, ...items.map((v) => ({ value: String(v.version), label: `v${v.version} · ${fmtDate(v.createdAt)}` }))]

  return (
    <div className="grid gap-6 lg:grid-cols-[minmax(0,320px)_1fr]">
      <Section title="Versiones anteriores">
        <ol className="space-y-1.5">
          {items.map((v) => (
            <li key={v.id} className="rounded-md border border-border bg-elevated px-3 py-2">
              <div className="flex items-center gap-2">
                <span className="font-mono text-xs font-medium">v{v.version}</span>
                <span className="ml-auto font-mono text-[10px] text-fg-subtle">{fmtDate(v.createdAt)}</span>
              </div>
              <p className="text-xs text-fg-muted">{v.editedByName ?? "—"}</p>
              {v.note && <p className="mt-1 text-xs">{v.note}</p>}
              <div className="mt-1 flex flex-wrap gap-1">
                <Button variant="ghost" size="sm" className="h-7 text-xs" onClick={() => setViewing(v.version)} aria-label={`Ver v${v.version}`}>
                  <Eye className="h-3 w-3" aria-hidden />
                  Ver
                </Button>
                {entry.canRestore && (
                  <Button variant="ghost" size="sm" className="h-7 text-xs" onClick={() => setRestoring(v.version)} aria-label={`Restaurar v${v.version}`}>
                    <RotateCcw className="h-3 w-3" aria-hidden />
                    Restaurar
                  </Button>
                )}
              </div>
            </li>
          ))}
        </ol>
      </Section>
      <div className="min-w-0 space-y-6">
        {viewing !== null ? (
          <Section
            title={`Contenido de la versión ${viewing}`}
            actions={
              <Button variant="ghost" size="sm" onClick={() => setViewing(null)}>
                Volver a comparar
              </Button>
            }
          >
            {viewed.isPending ? (
              <LoadingBlock />
            ) : viewed.isError ? (
              <ErrorBlock error={viewed.error} />
            ) : (
              <article className="space-y-3 rounded-lg border border-border bg-elevated p-4">
                <h3 className="text-lg font-semibold">{viewed.data.data.title}</h3>
                <MarkdownView source={viewed.data.data.description} />
              </article>
            )}
          </Section>
        ) : (
          <Section title="Comparar">
            <div className="flex flex-wrap items-center gap-2 text-sm">
              <span>De</span>
              <VersionSelect value={effectiveFrom} onChange={setFrom} options={options} label="Versión inicial" />
              <span>a</span>
              <VersionSelect value={to} onChange={setTo} options={options} label="Versión final" />
            </div>
            {effectiveFrom === to ? (
              <EmptyLine>Elige dos versiones distintas.</EmptyLine>
            ) : diff.isPending ? (
              <LoadingBlock rows={2} label="Calculando diferencias" />
            ) : diff.isError ? (
              <ErrorBlock error={diff.error} onRetry={() => void diff.refetch()} />
            ) : (
              <DiffViewer before={before} after={after} labels={LABELS} textFields={["description"]} />
            )}
          </Section>
        )}
      </div>

      <ConfirmDialog
        open={restoring !== null}
        onOpenChange={(o) => !o && setRestoring(null)}
        title={`¿Restaurar la versión ${restoring}?`}
        description="Se crea una versión nueva con el título, el contenido y los procesos vinculados de esa versión (solo los que aún puedes ver). Los adjuntos no cambian. La versión actual queda en el historial."
        confirmLabel="Restaurar"
        pending={restore.isPending}
        onConfirm={() =>
          restoring !== null &&
          restore.mutate(restoring, {
            onSuccess: () => {
              setRestoring(null)
              setFrom(null)
              setTo(CURRENT)
            },
          })
        }
      />
    </div>
  )
}

function VersionSelect({ value, onChange, options, label }: { value: string; onChange: (v: string) => void; options: { value: string; label: string }[]; label: string }) {
  return (
    <Select value={value} onValueChange={onChange}>
      <SelectTrigger className="w-56" aria-label={label}>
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
  )
}
