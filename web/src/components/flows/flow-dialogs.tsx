import * as React from "react"
import { useNavigate } from "@tanstack/react-router"
import { Copy, KeyRound, Loader2, Play, RotateCw, Trash2 } from "lucide-react"
import { toast } from "sonner"
import { type FlowDetail, useFlowActions } from "@/api/flows"
import { ConfirmDialog } from "@/components/work/common"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"

/** Ejecutar el flow con una entrada JSON. Al crear la ejecución, abre su detalle. */
export function RunFlowDialog({ flow, open, onOpenChange }: { flow: FlowDetail; open: boolean; onOpenChange: (o: boolean) => void }) {
  const navigate = useNavigate()
  const { run } = useFlowActions(flow.id)
  const [input, setInput] = React.useState("{}")
  const [error, setError] = React.useState<string | null>(null)

  const submit = (e: React.FormEvent) => {
    e.preventDefault()
    let parsed: unknown = undefined
    if (input.trim()) {
      try {
        parsed = JSON.parse(input)
      } catch {
        return setError("La entrada no es JSON válido")
      }
    }
    setError(null)
    run.mutate(parsed, {
      onSuccess: ({ executionId }) => {
        onOpenChange(false)
        toast.success("Ejecución en cola")
        void navigate({ to: "/flows/$id/ejecuciones/$executionId", params: { id: flow.id, executionId } })
      },
    })
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent>
        <form onSubmit={submit} className="space-y-4">
          <DialogHeader>
            <DialogTitle>Ejecutar «{flow.name}»</DialogTitle>
            <DialogDescription>Se ejecuta la versión guardada (v{flow.version}). La entrada queda disponible como `input`.</DialogDescription>
          </DialogHeader>
          <div className="space-y-1.5">
            <Label htmlFor="run-input">Entrada (JSON)</Label>
            <Textarea
              id="run-input"
              value={input}
              onChange={(e) => setInput(e.target.value)}
              className="min-h-[140px] font-mono text-xs"
              spellCheck={false}
              aria-invalid={Boolean(error)}
            />
            {error && <p className="text-xs text-danger">{error}</p>}
          </div>
          {!flow.active && <p className="text-xs text-warning">El flujo está inactivo; puede que el servidor no permita ejecutarlo hasta activarlo.</p>}
          <DialogFooter>
            <Button type="button" variant="outline" onClick={() => onOpenChange(false)}>
              Cancelar
            </Button>
            <Button type="submit" disabled={run.isPending}>
              {run.isPending ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <Play className="h-3.5 w-3.5" aria-hidden />}
              Ejecutar
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}

const copy = (text: string) => void navigator.clipboard?.writeText(text).then(() => toast.success("Copiado"))

/**
 * Token del webhook: crear, rotar (crear de nuevo invalida el anterior) y revocar.
 * El token se muestra UNA sola vez, al crearlo.
 */
export function WebhookDialog({ flow, open, onOpenChange, canEdit }: { flow: FlowDetail; open: boolean; onOpenChange: (o: boolean) => void; canEdit: boolean }) {
  const { createToken, revokeToken } = useFlowActions(flow.id)
  const [revoking, setRevoking] = React.useState(false)
  const created = createToken.data
  const reset = createToken.reset

  // Al cerrar se olvida el token: no se puede volver a ver.
  const close = (o: boolean) => {
    if (!o) reset()
    onOpenChange(o)
  }

  return (
    <Dialog open={open} onOpenChange={close}>
      <DialogContent>
        <DialogHeader>
          <DialogTitle>Webhook del flujo</DialogTitle>
          <DialogDescription>
            Un sistema externo puede iniciar este flujo con una petición POST. El token se muestra una sola vez; guárdalo en un lugar seguro.
          </DialogDescription>
        </DialogHeader>

        {created ? (
          <output className="block space-y-3">
            <p className="text-sm font-medium text-success">Token generado. Cópialo ahora: no se volverá a mostrar.</p>
            <CopyField label="URL" value={created.url} onCopy={copy} />
            <CopyField label="Cabecera" value={created.header} onCopy={copy} />
            <CopyField label="Token" value={created.token} onCopy={copy} secret />
          </output>
        ) : (
          <p className="flex items-center gap-2 text-sm text-fg-muted">
            <KeyRound className="h-4 w-4" aria-hidden />
            {flow.hasWebhook ? "El flujo tiene un token activo." : "El flujo no tiene token de webhook."}
          </p>
        )}

        <DialogFooter className="gap-2">
          {canEdit && flow.hasWebhook && !created && (
            <Button variant="ghost" className="text-danger" onClick={() => setRevoking(true)}>
              <Trash2 className="h-3.5 w-3.5" aria-hidden />
              Revocar
            </Button>
          )}
          {canEdit && !created && (
            <Button onClick={() => createToken.mutate()} disabled={createToken.isPending}>
              {createToken.isPending ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <RotateCw className="h-3.5 w-3.5" aria-hidden />}
              {flow.hasWebhook ? "Rotar token" : "Crear token"}
            </Button>
          )}
          <Button variant="outline" onClick={() => close(false)}>
            Cerrar
          </Button>
        </DialogFooter>

        <ConfirmDialog
          open={revoking}
          onOpenChange={setRevoking}
          title="¿Revocar el token?"
          description="Las llamadas con el token actual dejarán de funcionar."
          confirmLabel="Revocar"
          destructive
          pending={revokeToken.isPending}
          onConfirm={() => revokeToken.mutate(undefined, { onSuccess: () => setRevoking(false) })}
        />
      </DialogContent>
    </Dialog>
  )
}

function CopyField({ label, value, onCopy, secret }: { label: string; value: string; onCopy: (v: string) => void; secret?: boolean }) {
  const id = React.useId()
  return (
    <div className="space-y-1">
      <Label htmlFor={id}>{label}</Label>
      <div className="flex gap-1.5">
        <Input id={id} value={value} readOnly className="font-mono text-xs" autoComplete="off" data-secret={secret ? "true" : undefined} onFocus={(e) => e.currentTarget.select()} />
        <Button type="button" variant="outline" size="icon" onClick={() => onCopy(value)} aria-label={`Copiar ${label.toLowerCase()}`}>
          <Copy className="h-3.5 w-3.5" />
        </Button>
      </div>
    </div>
  )
}
