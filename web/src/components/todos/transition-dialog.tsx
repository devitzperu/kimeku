import * as React from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { Loader2 } from "lucide-react"
import { toast } from "sonner"
import { api, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { FormError } from "@/components/admin/field"
import { qk } from "@/components/admin/catalog"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"
import { type Todo, TRANSITIONS, type TransitionAction } from "./todo-meta"

export function useTransition() {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: ({ id, action, reason }: { id: string; action: TransitionAction; reason?: string }) =>
      unwrap(
        api.POST("/api/todos/{id}/{action}", {
          params: { path: { id, action } },
          body: { reason: reason?.trim() ? reason.trim() : null },
        }),
      ),
    meta: { silentError: true },
    onSuccess: (res) => {
      void qc.invalidateQueries({ queryKey: qk.todos })
      if (res.nextOccurrence) toast.success("Se programó la siguiente ocurrencia")
    },
  })
}

/** Diálogo de transición con motivo opcional. */
export function TransitionDialog({
  todo,
  action,
  onOpenChange,
}: {
  todo: Pick<Todo, "id" | "title"> | null
  action: TransitionAction | null
  onOpenChange: (open: boolean) => void
}) {
  return (
    <Dialog open={Boolean(todo && action)} onOpenChange={onOpenChange}>
      <DialogContent className="max-w-md">
        {todo && action && <TransitionForm todo={todo} action={action} onDone={() => onOpenChange(false)} />}
      </DialogContent>
    </Dialog>
  )
}

/** Vive dentro del contenido del diálogo: se monta de nuevo (estado limpio) en cada apertura. */
function TransitionForm({ todo, action, onDone }: { todo: Pick<Todo, "id" | "title">; action: TransitionAction; onDone: () => void }) {
  const [reason, setReason] = React.useState("")
  const mutation = useTransition()
  const meta = TRANSITIONS[action]

  function submit(e: React.FormEvent) {
    e.preventDefault()
    mutation.mutate(
      { id: todo.id, action, reason },
      {
        onSuccess: () => {
          toast.success(`${meta.label}: «${todo.title}»`)
          onDone()
        },
      },
    )
  }

  return (
    <form onSubmit={submit} className="space-y-4">
      <DialogHeader>
        <DialogTitle>{meta.title}</DialogTitle>
        <DialogDescription>
          «{todo.title}». {meta.description}
        </DialogDescription>
      </DialogHeader>
      <div className="space-y-1.5">
        <Label htmlFor="transition-reason">Motivo (opcional)</Label>
        <Textarea id="transition-reason" value={reason} onChange={(e) => setReason(e.target.value)} maxLength={1000} rows={3} />
      </div>
      <FormError message={mutation.error ? errorMessage(mutation.error) : null} />
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onDone}>
          Volver
        </Button>
        <Button type="submit" variant={meta.destructive ? "destructive" : "default"} disabled={mutation.isPending}>
          {mutation.isPending && <Loader2 className="animate-spin" aria-hidden />}
          {meta.label}
        </Button>
      </DialogFooter>
    </form>
  )
}
