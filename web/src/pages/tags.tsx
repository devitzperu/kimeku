import * as React from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { Loader2, Pencil, Plus, Tag, Trash2 } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, useSession, useTags } from "@/components/admin/catalog"
import { ColorPicker, isHexColor, TAG_COLORS, TagChip } from "@/components/admin/color-picker"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { Field, FormError } from "@/components/admin/field"
import { QueryState } from "@/components/admin/query-state"
import { PageHeader } from "@/components/layout/page-header"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"

type TagView = Schemas["TagView"]

export function TagsPage() {
  const me = useSession()
  // Crear: EDITOR o más; editar y eliminar: solo ADMIN (lo verifica el servidor).
  const canCreate = me?.role === "ADMIN" || me?.role === "EDITOR"
  const isAdmin = me?.role === "ADMIN"
  const qc = useQueryClient()
  const tags = useTags()
  const [editing, setEditing] = React.useState<TagView | "new" | null>(null)
  const [deleting, setDeleting] = React.useState<TagView | null>(null)
  const del = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/tags/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.tags })
      toast.success("Etiqueta eliminada")
    },
  })

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="D · Configuración"
        title="Etiquetas"
        description="Etiquetas para clasificar procesos, bitácora y actividades."
        actions={
          canCreate && (
            <Button onClick={() => setEditing("new")}>
              <Plus aria-hidden /> Nueva etiqueta
            </Button>
          )
        }
      />
      <QueryState
        query={tags}
        isEmpty={(d) => d.length === 0}
        empty={{ icon: <Tag className="h-5 w-5" />, title: "Sin etiquetas", description: "Crea etiquetas con color para encontrar todo más rápido." }}
      >
        {(items) => (
          <ul className="divide-y divide-border rounded-lg border border-border bg-elevated">
            {items.map((t) => (
              <li key={t.id} className="flex items-center gap-3 px-4 py-2.5">
                <TagChip name={t.name} color={t.color} className="text-sm" />
                <span className="ml-auto font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
                  {t.processCount} procesos · {t.todoCount} actividades
                </span>
                {isAdmin && (
                  <>
                    <Button variant="ghost" size="icon-sm" aria-label={`Editar ${t.name}`} onClick={() => setEditing(t)}>
                      <Pencil aria-hidden />
                    </Button>
                    <Button variant="ghost" size="icon-sm" aria-label={`Eliminar ${t.name}`} onClick={() => setDeleting(t)}>
                      <Trash2 aria-hidden />
                    </Button>
                  </>
                )}
              </li>
            ))}
          </ul>
        )}
      </QueryState>
      <Dialog open={editing !== null} onOpenChange={(o) => !o && setEditing(null)}>
        <DialogContent className="max-w-md" aria-describedby={undefined}>
          {editing !== null && <TagForm tag={editing === "new" ? null : editing} onDone={() => setEditing(null)} />}
        </DialogContent>
      </Dialog>
      <ConfirmDialog
        open={Boolean(deleting)}
        onOpenChange={(o) => !o && setDeleting(null)}
        title="Eliminar etiqueta"
        description={deleting ? `Se quitará «${deleting.name}» de ${deleting.processCount} procesos y ${deleting.todoCount} actividades.` : undefined}
        onConfirm={() => del.mutateAsync(deleting?.id ?? "")}
      />
    </div>
  )
}

function TagForm({ tag, onDone }: { tag: TagView | null; onDone: () => void }) {
  const qc = useQueryClient()
  const [name, setName] = React.useState(tag?.name ?? "")
  const [color, setColor] = React.useState(tag?.color ?? TAG_COLORS[6] ?? "#3b82f6")
  const save = useMutation({
    mutationFn: () => {
      const body = { name: name.trim(), color }
      return tag ? unwrap(api.PUT("/api/tags/{id}", { params: { path: { id: tag.id } }, body })) : unwrap(api.POST("/api/tags", { body }))
    },
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.tags })
      toast.success(tag ? "Etiqueta actualizada" : "Etiqueta creada")
      onDone()
    },
  })
  const valid = name.trim().length > 0 && isHexColor(color)
  return (
    <form
      className="space-y-4"
      onSubmit={(e) => {
        e.preventDefault()
        if (valid) save.mutate()
      }}
    >
      <DialogHeader>
        <DialogTitle>{tag ? "Editar etiqueta" : "Nueva etiqueta"}</DialogTitle>
      </DialogHeader>
      <Field id="tag-name" label="Nombre">
        <Input id="tag-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={100} required autoFocus />
      </Field>
      <Field id="tag-color" label="Color">
        <ColorPicker id="tag-color" value={color} onChange={setColor} />
      </Field>
      <div className="text-xs text-fg-muted">
        Vista previa: <TagChip name={name.trim() || "Etiqueta"} color={isHexColor(color) ? color : "#6b7280"} />
      </div>
      <FormError message={save.error ? errorMessage(save.error) : null} />
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onDone}>
          Cancelar
        </Button>
        <Button type="submit" disabled={!valid || save.isPending}>
          {save.isPending && <Loader2 className="animate-spin" aria-hidden />}
          Guardar
        </Button>
      </DialogFooter>
    </form>
  )
}
