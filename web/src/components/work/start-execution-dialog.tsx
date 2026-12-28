import * as React from "react"
import { useNavigate } from "@tanstack/react-router"
import { format } from "date-fns"
import { Loader2, Play } from "lucide-react"
import { useCreateHistorial } from "@/api/historial"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { ProcessPicker } from "./process-picker"

const today = () => format(Date.now(), "dd/MM/yyyy")

/**
 * "Iniciar ejecución": crea un historial del proceso (sus pasos son los subprocesos directos)
 * y abre su detalle. Sin `processId` fijo, deja elegir el proceso.
 */
export function StartExecutionDialog({
  open,
  onOpenChange,
  processId: fixedProcess,
  processTitle,
}: {
  open: boolean
  onOpenChange: (o: boolean) => void
  processId?: string
  processTitle?: string
}) {
  const navigate = useNavigate()
  const create = useCreateHistorial()
  const [processId, setProcessId] = React.useState<string | null>(fixedProcess ?? null)
  const [title, setTitle] = React.useState("")
  const [notes, setNotes] = React.useState("")
  const [lastOpen, setLastOpen] = React.useState(open)
  if (open !== lastOpen) {
    setLastOpen(open)
    if (open) {
      setProcessId(fixedProcess ?? null)
      setTitle(processTitle ? `${processTitle} · ${today()}` : "")
      setNotes("")
    }
  }

  const submit = (e: React.FormEvent) => {
    e.preventDefault()
    if (!processId || !title.trim()) return
    create.mutate(
      { processId, title: title.trim(), notes: notes.trim() || null },
      {
        onSuccess: (h) => {
          onOpenChange(false)
          void navigate({ to: "/historial/$id", params: { id: h.id } })
        },
      },
    )
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <form onSubmit={submit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>Iniciar ejecución</DialogTitle>
            <DialogDescription>Deja constancia de quién hizo cada paso y cuándo. Se guarda la versión actual del proceso.</DialogDescription>
          </DialogHeader>
          {!fixedProcess && (
            <div className="space-y-1.5">
              <Label htmlFor="se-process">Proceso</Label>
              <ProcessPicker id="se-process" value={processId} onChange={setProcessId} />
            </div>
          )}
          <div className="space-y-1.5">
            <Label htmlFor="se-title">Título</Label>
            <Input id="se-title" value={title} onChange={(e) => setTitle(e.target.value)} maxLength={200} autoFocus />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="se-notes">Notas (opcional)</Label>
            <Textarea id="se-notes" value={notes} onChange={(e) => setNotes(e.target.value)} className="min-h-[70px]" />
          </div>
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
              Cancelar
            </Button>
            <Button type="submit" disabled={!processId || !title.trim() || create.isPending}>
              {create.isPending ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <Play className="h-3.5 w-3.5" aria-hidden />}
              Iniciar
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
