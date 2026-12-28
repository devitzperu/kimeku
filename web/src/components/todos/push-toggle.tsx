import * as React from "react"
import { Bell, BellOff, Loader2 } from "lucide-react"
import { toast } from "sonner"
import { errorMessage } from "@/api/query"
import { Switch } from "@/components/ui/switch"
import { getPushState, type PushState, subscribePush, unsubscribePush } from "./push"

const HELP: Record<PushState, string> = {
  unsupported: "Tu navegador no admite notificaciones push.",
  disabled: "El servidor no tiene configuradas las notificaciones push.",
  denied: "Bloqueaste las notificaciones; actívalas en la configuración del navegador.",
  subscribed: "Recibirás las alarmas de tus actividades en este dispositivo.",
  unsubscribed: "Activa para recibir las alarmas aunque Kimeku esté cerrado.",
}

/** Interruptor de notificaciones push para este navegador. */
export function PushToggle() {
  const [state, setState] = React.useState<PushState | null>(null)
  const [busy, setBusy] = React.useState(false)

  React.useEffect(() => {
    let alive = true
    getPushState()
      .then((s) => alive && setState(s))
      .catch(() => alive && setState("unsupported"))
    return () => {
      alive = false
    }
  }, [])

  async function toggle(on: boolean) {
    setBusy(true)
    try {
      if (on) {
        await subscribePush()
        setState("subscribed")
        toast.success("Notificaciones activadas")
      } else {
        await unsubscribePush()
        setState("unsubscribed")
        toast.success("Notificaciones desactivadas")
      }
    } catch (err) {
      const reason = (err as { reason?: PushState }).reason
      if (reason) setState(reason)
      toast.error(errorMessage(err))
    } finally {
      setBusy(false)
    }
  }

  const checked = state === "subscribed"
  const disabled = busy || state === null || state === "unsupported" || state === "denied" || state === "disabled"
  return (
    <div className="flex items-start gap-3 rounded-md border border-border bg-elevated px-3 py-2.5">
      {checked ? <Bell className="mt-0.5 h-4 w-4 text-accent" aria-hidden /> : <BellOff className="mt-0.5 h-4 w-4 text-fg-subtle" aria-hidden />}
      <div className="min-w-0 flex-1">
        <label htmlFor="push-toggle" className="text-sm font-medium">
          Notificaciones push
        </label>
        <p className="text-xs text-fg-muted">{state ? HELP[state] : "Comprobando…"}</p>
      </div>
      {busy && <Loader2 className="mt-0.5 h-4 w-4 animate-spin text-fg-muted" aria-hidden />}
      <Switch id="push-toggle" checked={checked} disabled={disabled} onCheckedChange={(v) => void toggle(v)} />
    </div>
  )
}
