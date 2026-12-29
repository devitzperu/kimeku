import * as React from "react"
import { useNavigate } from "@tanstack/react-router"
import { Loader2 } from "lucide-react"
import { useCreateProcess } from "@/api/processes"
import { ProcessPicker } from "@/components/work/process-picker"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"

/** Crear un proceso (opcionalmente como subproceso de `parentId`). Al crear, abre su detalle en edición. */
export function NewProcessDialog({
  open,
  onOpenChange,
  parentId: initialParent = null,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  parentId?: string | null
}) {
  const navigate = useNavigate()
  const create = useCreateProcess()
  const [title, setTitle] = React.useState("")
  const [parentId, setParentId] = React.useState<string | null>(initialParent)
  const [error, setError] = React.useState<string | null>(null)
  const [lastOpen, setLastOpen] = React.useState(open)
  if (open !== lastOpen) {
    setLastOpen(open)
    if (open) {
      setTitle("")
      setParentId(initialParent)
      setError(null)
    }
  }

  const submit = (e: React.FormEvent) => {
    e.preventDefault()
    const t = title.trim()
    if (!t) return setError("Escribe un título")
    if (t.length > 200) return setError("Máximo 200 caracteres")
    create.mutate(
      { title: t, parentId },
      {
        onSuccess: (p) => {
          onOpenChange(false)
          void navigate({ to: "/procesos/$id", params: { id: p.id }, search: { tab: "editar" } })
        },
      },
    )
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <form onSubmit={submit} className="space-y-4" noValidate>
          <DialogHeader>
            <DialogTitle>{initialParent ? "Nuevo subproceso" : "Nuevo proceso"}</DialogTitle>
            <DialogDescription>Después podrás describir sus pasos, responsables y adjuntos.</DialogDescription>
          </DialogHeader>
          <div className="space-y-1.5">
            <Label htmlFor="np-title">Título</Label>
            <Input
              id="np-title"
              value={title}
              onChange={(e) => setTitle(e.target.value)}
              maxLength={200}
              autoFocus
              aria-invalid={Boolean(error)}
              aria-describedby={error ? "np-title-error" : undefined}
            />
            {error && (
              <p id="np-title-error" className="text-xs text-danger">
                {error}
              </p>
            )}
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="np-parent">Proceso padre</Label>
            <ProcessPicker id="np-parent" value={parentId} onChange={setParentId} allowNone />
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
              Cancelar
            </Button>
            <Button type="submit" disabled={create.isPending}>
              {create.isPending && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
              Crear
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
