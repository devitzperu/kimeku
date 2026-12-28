import * as React from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Loader2, Mail, Plus, XCircle } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, type Role, ROLE_LABEL, useClients } from "@/components/admin/catalog"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { Field, FormError } from "@/components/admin/field"
import { relativeTime } from "@/components/admin/format"
import { NativeSelect } from "@/components/admin/native-select"
import { QueryState } from "@/components/admin/query-state"
import { SecretOnce } from "@/components/admin/secret-once"
import { PageHeader } from "@/components/layout/page-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { formatDateTime } from "@/lib/utils"

type Invitation = Schemas["InvitationView"]
const STATUS: Record<string, { label: string; variant: "info" | "success" | "outline" }> = {
  pending: { label: "Pendiente", variant: "info" },
  accepted: { label: "Aceptada", variant: "success" },
  expired: { label: "Caducada", variant: "outline" },
}
const TTL_OPTIONS = [
  { hours: 24, label: "1 día" },
  { hours: 72, label: "3 días" },
  { hours: 168, label: "7 días" },
  { hours: 720, label: "30 días" },
]

export function InvitacionesPage() {
  const qc = useQueryClient()
  const clients = useClients()
  const invitations = useQuery({ queryKey: qk.invitations, queryFn: () => unwrap(api.GET("/api/users/invitations")) })
  const [creating, setCreating] = React.useState(false)
  const [revoking, setRevoking] = React.useState<Invitation | null>(null)
  const revoke = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/users/invitations/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.invitations })
      toast.success("Invitación revocada")
    },
  })
  const clientName = (id?: string | null) => clients.data?.find((c) => c.id === id)?.name

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="F · Configuración"
        title="Invitaciones"
        description="Invita personas por enlace. El enlace se muestra una sola vez; compártelo por un canal seguro."
        actions={
          <Button onClick={() => setCreating(true)}>
            <Plus aria-hidden /> Nueva invitación
          </Button>
        }
      />
      <QueryState
        query={invitations}
        isEmpty={(d) => d.length === 0}
        empty={{ icon: <Mail className="h-5 w-5" />, title: "Sin invitaciones", description: "Crea una invitación para sumar a alguien a la organización." }}
      >
        {(items) => (
          <div className="rounded-lg border border-border bg-elevated">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Correo</TableHead>
                  <TableHead>Rol</TableHead>
                  <TableHead>Estado</TableHead>
                  <TableHead className="hidden md:table-cell">Caduca</TableHead>
                  <TableHead className="w-10">
                    <span className="sr-only">Acciones</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((i) => {
                  const st = STATUS[i.status] ?? { label: i.status, variant: "outline" as const }
                  return (
                    <TableRow key={i.id}>
                      <TableCell className="font-medium">{i.email}</TableCell>
                      <TableCell>
                        {ROLE_LABEL[i.role as Role] ?? i.role}
                        {i.clientId && <span className="text-xs text-fg-muted"> · {clientName(i.clientId) ?? "cliente"}</span>}
                      </TableCell>
                      <TableCell>
                        <Badge variant={st.variant}>{st.label}</Badge>
                      </TableCell>
                      <TableCell className="hidden text-xs text-fg-muted md:table-cell" title={formatDateTime(i.expiresAt)}>
                        {i.status === "accepted" ? `Aceptada ${relativeTime(i.acceptedAt)}` : relativeTime(i.expiresAt)}
                      </TableCell>
                      <TableCell>
                        {i.status === "pending" && (
                          <Button variant="ghost" size="icon-sm" aria-label={`Revocar invitación de ${i.email}`} onClick={() => setRevoking(i)}>
                            <XCircle aria-hidden />
                          </Button>
                        )}
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </div>
        )}
      </QueryState>
      <Dialog open={creating} onOpenChange={setCreating}>
        <DialogContent className="max-w-md">{creating && <InviteForm clients={clients.data ?? []} onDone={() => setCreating(false)} />}</DialogContent>
      </Dialog>
      <ConfirmDialog
        open={revoking !== null}
        onOpenChange={(o) => !o && setRevoking(null)}
        title="Revocar invitación"
        description={revoking ? `El enlace enviado a ${revoking.email} dejará de funcionar.` : undefined}
        confirmLabel="Revocar"
        onConfirm={() => revoke.mutateAsync(revoking?.id ?? "")}
      />
    </div>
  )
}

function InviteForm({ clients, onDone }: { clients: Schemas["ClientView"][]; onDone: () => void }) {
  const qc = useQueryClient()
  const [email, setEmail] = React.useState("")
  const [role, setRole] = React.useState<Role>("EDITOR")
  const [clientId, setClientId] = React.useState("")
  const [ttl, setTtl] = React.useState(72)
  const [created, setCreated] = React.useState<Schemas["CreatedInvitation"] | null>(null)
  const create = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST("/api/users/invitations", {
          body: { email: email.trim(), role, clientId: role === "CLIENT" ? clientId : null, expiresInHours: ttl },
        }),
      ),
    meta: { silentError: true },
    onSuccess: (res) => {
      setCreated(res)
      void qc.invalidateQueries({ queryKey: qk.invitations })
    },
  })

  if (created) {
    const url = new URL(created.url, window.location.origin).toString()
    return (
      <div className="space-y-4">
        <DialogHeader>
          <DialogTitle>Invitación creada</DialogTitle>
          <DialogDescription>Envía este enlace a {created.invitation.email}. Caduca {relativeTime(created.invitation.expiresAt)}.</DialogDescription>
        </DialogHeader>
        <SecretOnce label="enlace de invitación" value={url} hint="Cópialo ahora: por seguridad no se volverá a mostrar." />
        <DialogFooter>
          <Button onClick={onDone}>Listo</Button>
        </DialogFooter>
      </div>
    )
  }

  const valid = /^\S+@\S+\.\S+$/.test(email.trim()) && (role !== "CLIENT" || clientId)
  return (
    <form
      className="space-y-4"
      onSubmit={(e) => {
        e.preventDefault()
        if (valid) create.mutate()
      }}
    >
      <DialogHeader>
        <DialogTitle>Nueva invitación</DialogTitle>
        <DialogDescription>La persona elegirá su nombre y contraseña al aceptar.</DialogDescription>
      </DialogHeader>
      <Field id="invite-email" label="Correo">
        <Input id="invite-email" type="email" value={email} onChange={(e) => setEmail(e.target.value)} maxLength={254} required autoFocus />
      </Field>
      <div className="grid grid-cols-2 gap-3">
        <Field id="invite-role" label="Rol">
          <NativeSelect id="invite-role" value={role} onChange={(e) => setRole(e.target.value as Role)}>
            {(["ADMIN", "EDITOR", "VIEWER", "CLIENT"] as Role[]).map((r) => (
              <option key={r} value={r}>
                {ROLE_LABEL[r]}
              </option>
            ))}
          </NativeSelect>
        </Field>
        <Field id="invite-ttl" label="Caduca en">
          <NativeSelect id="invite-ttl" value={ttl} onChange={(e) => setTtl(Number(e.target.value))}>
            {TTL_OPTIONS.map((o) => (
              <option key={o.hours} value={o.hours}>
                {o.label}
              </option>
            ))}
          </NativeSelect>
        </Field>
      </div>
      {role === "CLIENT" && (
        <Field id="invite-client" label="Cliente" hint="Solo verá el portal con lo compartido con este cliente.">
          <NativeSelect id="invite-client" value={clientId} onChange={(e) => setClientId(e.target.value)}>
            <option value="">Selecciona…</option>
            {clients.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </NativeSelect>
        </Field>
      )}
      <FormError message={create.error ? errorMessage(create.error) : null} />
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onDone}>
          Cancelar
        </Button>
        <Button type="submit" disabled={!valid || create.isPending}>
          {create.isPending && <Loader2 className="animate-spin" aria-hidden />}
          Crear invitación
        </Button>
      </DialogFooter>
    </form>
  )
}
