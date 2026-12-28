import * as React from "react"
import { Check, Copy, ShieldAlert } from "lucide-react"
import { toast } from "sonner"
import { Button } from "@/components/ui/button"

/** Muestra un secreto (API key, enlace de invitación) UNA sola vez, con botón de copiar. */
export function SecretOnce({ label, value, hint }: { label: string; value: string; hint?: string }) {
  const [copied, setCopied] = React.useState(false)
  async function copy() {
    try {
      await navigator.clipboard.writeText(value)
      setCopied(true)
      toast.success("Copiado al portapapeles")
      setTimeout(() => setCopied(false), 2000)
    } catch {
      toast.error("No se pudo copiar; selecciona el texto y cópialo a mano")
    }
  }
  return (
    <div className="space-y-2 rounded-md border border-warning/40 bg-warning-subtle p-3">
      <p className="flex items-center gap-1.5 text-xs font-medium text-warning">
        <ShieldAlert className="h-3.5 w-3.5" aria-hidden />
        {hint ?? "Cópialo ahora: no se volverá a mostrar."}
      </p>
      <div className="flex items-center gap-2">
        <code aria-label={label} data-testid="secret-value" className="min-w-0 flex-1 select-all break-all rounded-sm bg-elevated px-2 py-1.5 font-mono text-xs">
          {value}
        </code>
        <Button type="button" size="sm" variant="outline" onClick={() => void copy()} aria-label={`Copiar ${label}`}>
          {copied ? <Check aria-hidden /> : <Copy aria-hidden />}
          {copied ? "Copiado" : "Copiar"}
        </Button>
      </div>
    </div>
  )
}
