/**
 * Formulario de edición de un proceso: título, descripción (Milkdown), pasos, áreas, clientes,
 * etiquetas, bloques de código y adjuntos. Envía `PUT /api/processes/{id}` con `expectedVersion`;
 * un 409 (otra persona guardó antes) muestra un aviso para recargar.
 */
import * as React from "react"
import { AlertTriangle, Loader2, Save } from "lucide-react"
import { ApiError } from "@/api/client"
import { useAreas, useClients, useCreateTag, useTags, useUsers } from "@/api/lookups"
import { type ProcessDetail, type ProcessStep, useUpdateProcess } from "@/api/processes"
import { errorMessage } from "@/api/query"
import { CreatableMultiSelect } from "@/components/shared/creatable-multi-select"
import type { UploadedFile } from "@/components/shared/file-upload"
import { MarkdownEditor } from "@/components/shared/lazy"
import { MultiSelect } from "@/components/shared/multi-select"
import { AttachmentsEditor } from "@/components/work/attachments"
import { Section } from "@/components/work/common"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { type CodeBlockDraft, CodeBlocksEditor, fromDrafts, toDrafts } from "./code-blocks"
import { cleanSteps, StepsEditor, validateSteps } from "./steps"

type Draft = {
  title: string
  description: string
  steps: ProcessStep[]
  areaIds: string[]
  clientIds: string[]
  tagIds: string[]
  codeBlocks: CodeBlockDraft[]
  detach: string[]
  attach: UploadedFile[]
  note: string
}

const draftOf = (p: ProcessDetail): Draft => ({
  title: p.title,
  description: p.description ?? "",
  steps: p.steps,
  areaIds: p.areas.map((a) => a.id),
  clientIds: p.clients.map((c) => c.id),
  tagIds: p.tags.map((t) => t.id),
  codeBlocks: toDrafts(p.codeBlocks),
  detach: [],
  attach: [],
  note: "",
})

export function ProcessForm({ process, onSaved, onCancel, onReload }: { process: ProcessDetail; onSaved: () => void; onCancel: () => void; onReload: () => Promise<unknown> }) {
  const [draft, setDraft] = React.useState<Draft>(() => draftOf(process))
  const [baseVersion, setBaseVersion] = React.useState(process.version)
  const [error, setError] = React.useState<string | null>(null)
  const [conflict, setConflict] = React.useState(false)
  const update = useUpdateProcess(process.id)
  const tags = useTags()
  const areas = useAreas()
  const clients = useClients()
  const users = useUsers()
  const createTag = useCreateTag()
  const set = <K extends keyof Draft>(k: K, v: Draft[K]) => setDraft((d) => ({ ...d, [k]: v }))

  const save = (e: React.FormEvent) => {
    e.preventDefault()
    const title = draft.title.trim()
    if (!title) return setError("El título es obligatorio")
    const stepsError = validateSteps(draft.steps)
    if (stepsError) return setError(stepsError)
    setError(null)
    update.mutate(
      {
        expectedVersion: baseVersion,
        title,
        description: draft.description,
        steps: cleanSteps(draft.steps),
        areaIds: draft.areaIds,
        clientIds: draft.clientIds,
        tagIds: draft.tagIds,
        codeBlocks: fromDrafts(draft.codeBlocks),
        attachFileIds: draft.attach.map((f) => f.id),
        detachFileIds: draft.detach,
        note: draft.note.trim() || null,
      },
      {
        onSuccess: () => onSaved(),
        onError: (err) => {
          if (err instanceof ApiError && err.status === 409) setConflict(true)
          else setError(errorMessage(err))
        },
      },
    )
  }

  const reload = async () => {
    await onReload()
    setConflict(false)
  }

  return (
    <form onSubmit={save} className="space-y-8" noValidate aria-label="Editar proceso">
      <div className="space-y-1.5">
        <Label htmlFor="pf-title">Título</Label>
        <Input id="pf-title" value={draft.title} onChange={(e) => set("title", e.target.value)} maxLength={200} />
      </div>

      <Section title="Descripción">
        <MarkdownEditor value={draft.description} onChange={(v) => set("description", v)} ariaLabel="Descripción del proceso" placeholder="Contexto, objetivo y alcance del proceso…" />
      </Section>

      <Section title="Pasos">
        <StepsEditor steps={draft.steps} onChange={(s) => set("steps", s)} users={users.data ?? []} />
      </Section>

      <div className="grid gap-4 md:grid-cols-3">
        <div className="space-y-1.5">
          <Label htmlFor="pf-areas">Áreas</Label>
          <MultiSelect id="pf-areas" options={(areas.data ?? []).map((a) => ({ value: a.id, label: a.name }))} selected={draft.areaIds} onChange={(v) => set("areaIds", v)} placeholder="Sin áreas" />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="pf-clients">Clientes</Label>
          <MultiSelect id="pf-clients" options={(clients.data ?? []).map((c) => ({ value: c.id, label: c.name }))} selected={draft.clientIds} onChange={(v) => set("clientIds", v)} placeholder="Sin clientes" />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="pf-tags">Etiquetas</Label>
          <CreatableMultiSelect
            id="pf-tags"
            options={(tags.data ?? []).map((t) => ({ value: t.id, label: t.name, color: t.color }))}
            selected={draft.tagIds}
            onChange={(v) => set("tagIds", v)}
            placeholder="Sin etiquetas"
            canCreate
            onCreate={async (name) => {
              try {
                const t = await createTag.mutateAsync({ name })
                return { value: t.id, label: t.name, color: t.color }
              } catch {
                return null
              }
            }}
          />
        </div>
      </div>

      <Section title="Bloques de código">
        <CodeBlocksEditor blocks={draft.codeBlocks} onChange={(b) => set("codeBlocks", b)} />
      </Section>

      <Section title="Adjuntos">
        <AttachmentsEditor
          existing={process.attachments}
          removed={draft.detach}
          onRemovedChange={(ids) => set("detach", ids)}
          added={draft.attach}
          onAddedChange={(f) => set("attach", f)}
        />
      </Section>

      <div className="space-y-1.5">
        <Label htmlFor="pf-note">Nota del cambio (opcional)</Label>
        <Input id="pf-note" value={draft.note} onChange={(e) => set("note", e.target.value)} placeholder="Qué cambiaste y por qué; queda en el historial de versiones" maxLength={500} />
      </div>

      {error && (
        <p role="alert" className="rounded-md border border-danger/30 bg-danger-subtle px-3 py-2 text-xs text-danger">
          {error}
        </p>
      )}

      <div className="sticky bottom-0 flex items-center justify-end gap-2 border-t border-border bg-bg/90 py-3 backdrop-blur">
        <span className="mr-auto font-mono text-[10px] uppercase tracking-wider text-fg-subtle">Editando sobre la versión {baseVersion}</span>
        <Button type="button" variant="outline" onClick={onCancel} disabled={update.isPending}>
          Cancelar
        </Button>
        <Button type="submit" disabled={update.isPending}>
          {update.isPending ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <Save className="h-3.5 w-3.5" aria-hidden />}
          Guardar versión
        </Button>
      </div>

      <Dialog open={conflict} onOpenChange={setConflict}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2">
              <AlertTriangle className="h-4 w-4 text-warning" aria-hidden />
              Otra persona modificó este proceso
            </DialogTitle>
            <DialogDescription>
              Mientras editabas se guardó una versión nueva. Recarga para ver los cambios; perderás lo que no hayas copiado. También puedes
              seguir editando y guardar encima de la versión nueva.
            </DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button
              variant="outline"
              onClick={async () => {
                const fresh = await onReload()
                const v = (fresh as { data?: ProcessDetail } | undefined)?.data?.version
                if (typeof v === "number") setBaseVersion(v)
                setConflict(false)
              }}
            >
              Guardar encima
            </Button>
            <Button
              onClick={async () => {
                await reload()
                onCancel()
              }}
            >
              Recargar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </form>
  )
}
