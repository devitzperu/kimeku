import * as React from "react"
import { Loader2 } from "lucide-react"
import { errorMessage } from "@/api/query"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"

/**
 * Confirmación de acciones destructivas. El error del servidor (p. ej. «no puedes quitar al
 * último ADMIN activo») se muestra dentro del diálogo, sin cerrarlo.
 */
export function ConfirmDialog({
  open,
  onOpenChange,
  title,
  description,
  confirmLabel = "Eliminar",
  destructive = true,
  onConfirm,
}: {
  open: boolean
  onOpenChange: (open: boolean) => void
  title: string
  description?: React.ReactNode
  confirmLabel?: string
  destructive?: boolean
  onConfirm: () => Promise<unknown>
}) {
  const [pending, setPending] = React.useState(false)
  return (
    <Dialog open={open} onOpenChange={(o) => !pending && onOpenChange(o)}>
      <DialogContent className="max-w-md">
        {/* Se monta en cada apertura: el error anterior no se arrastra. */}
        {open && (
          <ConfirmBody
            title={title}
            description={description}
            confirmLabel={confirmLabel}
            destructive={destructive}
            onConfirm={onConfirm}
            pending={pending}
            setPending={setPending}
            onClose={() => onOpenChange(false)}
          />
        )}
      </DialogContent>
    </Dialog>
  )
}

function ConfirmBody({
  title,
  description,
  confirmLabel,
  destructive,
  onConfirm,
  pending,
  setPending,
  onClose,
}: {
  title: string
  description?: React.ReactNode
  confirmLabel: string
  destructive: boolean
  onConfirm: () => Promise<unknown>
  pending: boolean
  setPending: (v: boolean) => void
  onClose: () => void
}) {
  const [error, setError] = React.useState<string | null>(null)
  async function confirm() {
    setPending(true)
    setError(null)
    try {
      await onConfirm()
      onClose()
    } catch (err) {
      setError(errorMessage(err))
    } finally {
      setPending(false)
    }
  }
  return (
    <>
      <DialogHeader>
        <DialogTitle>{title}</DialogTitle>
        {description && <DialogDescription>{description}</DialogDescription>}
      </DialogHeader>
      {error && (
        <p role="alert" className="rounded-md border border-danger/30 bg-danger-subtle px-3 py-2 text-sm text-danger">
          {error}
        </p>
      )}
      <DialogFooter>
        <Button variant="outline" onClick={onClose} disabled={pending}>
          Cancelar
        </Button>
        <Button variant={destructive ? "destructive" : "default"} onClick={() => void confirm()} disabled={pending}>
          {pending && <Loader2 className="animate-spin" aria-hidden />}
          {confirmLabel}
        </Button>
      </DialogFooter>
    </>
  )
}
