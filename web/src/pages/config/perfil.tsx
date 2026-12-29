import * as React from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { Loader2 } from "lucide-react"
import { toast } from "sonner"
import { meQueryKey } from "@/api/auth"
import { api, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, ROLE_LABEL, useSession } from "@/components/admin/catalog"
import { Field, FormError } from "@/components/admin/field"
import { PageHeader } from "@/components/layout/page-header"
import { PasswordInput } from "@/components/shared/password-input"
import { PushToggle } from "@/components/todos/push-toggle"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardHeader, CardTitle } from "@/components/ui/card"
import { Input } from "@/components/ui/input"

const MIN_PASSWORD = 10

export function PerfilPage() {
  const me = useSession()
  if (!me) return null
  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader ribbon="Mi cuenta" title="Perfil" description="Tus datos, contraseña y notificaciones." />
      <div className="grid gap-6 lg:grid-cols-2">
        <ProfileCard key={me.id} />
        <PasswordCard />
        <Card className="lg:col-span-2">
          <CardHeader>
            <CardTitle>Notificaciones</CardTitle>
            <CardDescription>Alarmas de tus actividades en este navegador.</CardDescription>
          </CardHeader>
          <CardContent>
            <PushToggle />
          </CardContent>
        </Card>
      </div>
    </div>
  )
}

function ProfileCard() {
  const me = useSession()
  const qc = useQueryClient()
  const [name, setName] = React.useState(me?.name ?? "")
  const save = useMutation({
    mutationFn: () => unwrap(api.PATCH("/api/users/{id}", { params: { path: { id: me?.id ?? "" } }, body: { name: name.trim() } })),
    meta: { silentError: true, successMessage: "Perfil actualizado" },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: meQueryKey })
      void qc.invalidateQueries({ queryKey: qk.users })
    },
  })
  if (!me) return null
  return (
    <Card>
      <CardHeader>
        <CardTitle>Datos</CardTitle>
        <CardDescription>
          {me.email} · <Badge variant="outline">{ROLE_LABEL[me.role] ?? me.role}</Badge>
        </CardDescription>
      </CardHeader>
      <CardContent>
        <form
          className="space-y-4"
          onSubmit={(e) => {
            e.preventDefault()
            if (name.trim() && name.trim() !== me.name) save.mutate()
          }}
        >
          <Field id="profile-name" label="Nombre">
            <Input id="profile-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={120} required autoComplete="name" />
          </Field>
          {me.areas.length > 0 && (
            <p className="text-xs text-fg-muted">Áreas: {me.areas.map((a) => a.name).join(", ")}</p>
          )}
          <FormError message={save.error ? errorMessage(save.error) : null} />
          <Button type="submit" disabled={!name.trim() || name.trim() === me.name || save.isPending}>
            {save.isPending && <Loader2 className="animate-spin" aria-hidden />}
            Guardar
          </Button>
        </form>
      </CardContent>
    </Card>
  )
}

function PasswordCard() {
  const [current, setCurrent] = React.useState("")
  const [next, setNext] = React.useState("")
  const [confirm, setConfirm] = React.useState("")
  const [error, setError] = React.useState<string | null>(null)
  const change = useMutation({
    mutationFn: () => unwrap(api.POST("/api/auth/password", { body: { currentPassword: current, newPassword: next } })),
    meta: { silentError: true },
    onSuccess: () => {
      setCurrent("")
      setNext("")
      setConfirm("")
      toast.success("Contraseña actualizada. Las demás sesiones se cerraron.")
    },
    onError: (err) => setError(errorMessage(err)),
  })
  function submit(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
    if (next.length < MIN_PASSWORD) return setError(`La nueva contraseña debe tener al menos ${MIN_PASSWORD} caracteres`)
    if (next !== confirm) return setError("Las contraseñas no coinciden")
    if (next === current) return setError("La nueva contraseña debe ser distinta de la actual")
    change.mutate()
  }
  return (
    <Card>
      <CardHeader>
        <CardTitle>Contraseña</CardTitle>
        <CardDescription>Al cambiarla se cierran tus otras sesiones.</CardDescription>
      </CardHeader>
      <CardContent>
        <form className="space-y-4" onSubmit={submit}>
          <Field id="pw-current" label="Contraseña actual">
            <PasswordInput id="pw-current" value={current} onChange={setCurrent} required autoComplete="current-password" showSuggest={false} showStrength={false} />
          </Field>
          <Field id="pw-new" label="Nueva contraseña">
            <PasswordInput id="pw-new" value={next} onChange={setNext} required minLength={MIN_PASSWORD} autoComplete="new-password" />
          </Field>
          <Field id="pw-confirm" label="Repite la nueva contraseña">
            <PasswordInput id="pw-confirm" value={confirm} onChange={setConfirm} required autoComplete="new-password" showSuggest={false} showStrength={false} />
          </Field>
          <FormError message={error} />
          <Button type="submit" disabled={!current || !next || change.isPending}>
            {change.isPending && <Loader2 className="animate-spin" aria-hidden />}
            Cambiar contraseña
          </Button>
        </form>
      </CardContent>
    </Card>
  )
}
