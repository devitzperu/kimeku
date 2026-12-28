import * as React from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { Link } from "@tanstack/react-router"
import { Bot, Loader2, MoreHorizontal, Pencil, Trash2, UserCheck, UserCog, UserPlus, UserX } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, type Role, ROLE_LABEL, useClients, useSession, useUsers } from "@/components/admin/catalog"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { Field, FormError } from "@/components/admin/field"
import { relativeTime } from "@/components/admin/format"
import { NativeSelect } from "@/components/admin/native-select"
import { QueryState } from "@/components/admin/query-state"
import { PageHeader } from "@/components/layout/page-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"

type User = Schemas["UserView"]
const ROLES: Role[] = ["ADMIN", "EDITOR", "VIEWER", "CLIENT"]

const patch = (id: string, body: Schemas["UpdateUserRequest"]) => unwrap(api.PATCH("/api/users/{id}", { params: { path: { id } }, body }))

/** Hace legibles los errores de la API (p. ej. al quitar el último ADMIN activo). */
export function userErrorMessage(err: unknown): string {
  const msg = errorMessage(err)
  if (/admin/i.test(msg) && /(últim|ultim|last)/i.test(msg)) {
    return `${msg}. Asigna primero el rol Administrador a otra persona activa.`
  }
  return msg
}

export function UsuariosPage() {
  const me = useSession()
  const qc = useQueryClient()
  const users = useUsers()
  const clients = useClients()
  const [editing, setEditing] = React.useState<User | null>(null)
  const [deleting, setDeleting] = React.useState<User | null>(null)
  const [toggling, setToggling] = React.useState<User | null>(null)
  const clientName = (id?: string | null) => clients.data?.find((c) => c.id === id)?.name

  const refresh = () => {
    void qc.invalidateQueries({ queryKey: qk.users })
    void qc.invalidateQueries({ queryKey: qk.clients })
  }
  const del = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/users/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      refresh()
      toast.success("Usuario eliminado")
    },
  })

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="E · Configuración"
        title="Usuarios"
        description="Personas con acceso y sus roles. El registro abierto está desactivado: se entra por invitación."
        actions={
          <Button asChild>
            <Link to="/configuracion/invitaciones">
              <UserPlus aria-hidden /> Invitar
            </Link>
          </Button>
        }
      />
      <QueryState
        query={users}
        isEmpty={(d) => d.length === 0}
        empty={{ icon: <UserCog className="h-5 w-5" />, title: "Sin usuarios", description: "Invita a tu equipo por correo." }}
      >
        {(items) => (
          <div className="rounded-lg border border-border bg-elevated">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Persona</TableHead>
                  <TableHead>Rol</TableHead>
                  <TableHead className="hidden md:table-cell">Último acceso</TableHead>
                  <TableHead>Estado</TableHead>
                  <TableHead className="w-10">
                    <span className="sr-only">Acciones</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((u) => {
                  const self = u.id === me?.id
                  return (
                    <TableRow key={u.id} className={u.disabledAt ? "opacity-60" : undefined}>
                      <TableCell>
                        <div className="flex items-center gap-2">
                          {u.isService && <Bot className="h-3.5 w-3.5 text-fg-subtle" aria-label="Cuenta de servicio" />}
                          <span className="font-medium">{u.name}</span>
                          {self && <Badge variant="accent">Tú</Badge>}
                        </div>
                        <p className="text-xs text-fg-muted">{u.email}</p>
                      </TableCell>
                      <TableCell>
                        <Badge variant={u.role === "ADMIN" ? "accent" : "default"}>{ROLE_LABEL[u.role as Role] ?? u.role}</Badge>
                        {u.role === "CLIENT" && <p className="mt-0.5 text-xs text-fg-muted">{clientName(u.clientId) ?? "—"}</p>}
                      </TableCell>
                      <TableCell className="hidden text-xs text-fg-muted md:table-cell">{u.lastLoginAt ? relativeTime(u.lastLoginAt) : "Nunca"}</TableCell>
                      <TableCell>{u.disabledAt ? <Badge variant="outline">Desactivado</Badge> : <Badge variant="success">Activo</Badge>}</TableCell>
                      <TableCell>
                        <DropdownMenu>
                          <DropdownMenuTrigger asChild>
                            <Button variant="ghost" size="icon-sm" aria-label={`Acciones de ${u.name}`}>
                              <MoreHorizontal aria-hidden />
                            </Button>
                          </DropdownMenuTrigger>
                          <DropdownMenuContent align="end">
                            <DropdownMenuItem onSelect={() => setEditing(u)}>
                              <Pencil aria-hidden /> Editar
                            </DropdownMenuItem>
                            {!self && (
                              <DropdownMenuItem onSelect={() => setToggling(u)}>
                                {u.disabledAt ? <UserCheck aria-hidden /> : <UserX aria-hidden />}
                                {u.disabledAt ? "Reactivar" : "Desactivar"}
                              </DropdownMenuItem>
                            )}
                            {!self && (
                              <>
                                <DropdownMenuSeparator />
                                <DropdownMenuItem className="text-danger" onSelect={() => setDeleting(u)}>
                                  <Trash2 aria-hidden /> Eliminar
                                </DropdownMenuItem>
                              </>
                            )}
                          </DropdownMenuContent>
                        </DropdownMenu>
                      </TableCell>
                    </TableRow>
                  )
                })}
              </TableBody>
            </Table>
          </div>
        )}
      </QueryState>

      <Dialog open={editing !== null} onOpenChange={(o) => !o && setEditing(null)}>
        <DialogContent className="max-w-md">
          {editing && (
            <UserForm
              user={editing}
              isSelf={editing.id === me?.id}
              clients={clients.data ?? []}
              onSave={async (body) => {
                await patch(editing.id, body)
                refresh()
                toast.success("Usuario actualizado")
                setEditing(null)
              }}
              onCancel={() => setEditing(null)}
            />
          )}
        </DialogContent>
      </Dialog>
      <ConfirmDialog
        open={toggling !== null}
        onOpenChange={(o) => !o && setToggling(null)}
        title={toggling?.disabledAt ? "Reactivar usuario" : "Desactivar usuario"}
        description={
          toggling?.disabledAt
            ? `${toggling.name} podrá volver a iniciar sesión.`
            : `${toggling?.name ?? ""} no podrá iniciar sesión y se cerrarán sus sesiones y API keys activas.`
        }
        confirmLabel={toggling?.disabledAt ? "Reactivar" : "Desactivar"}
        destructive={!toggling?.disabledAt}
        onConfirm={async () => {
          if (!toggling) return
          try {
            await patch(toggling.id, { disabled: !toggling.disabledAt })
          } catch (err) {
            throw new Error(userErrorMessage(err), { cause: err })
          }
          refresh()
          toast.success(toggling.disabledAt ? "Usuario reactivado" : "Usuario desactivado")
        }}
      />
      <ConfirmDialog
        open={deleting !== null}
        onOpenChange={(o) => !o && setDeleting(null)}
        title="Eliminar usuario"
        description={deleting ? `Se eliminará a ${deleting.name} (${deleting.email}). Su historial queda en la auditoría.` : undefined}
        onConfirm={async () => {
          try {
            await del.mutateAsync(deleting?.id ?? "")
          } catch (err) {
            throw new Error(userErrorMessage(err), { cause: err })
          }
        }}
      />
    </div>
  )
}

function UserForm({
  user,
  isSelf,
  clients,
  onSave,
  onCancel,
}: {
  user: User
  isSelf: boolean
  clients: Schemas["ClientView"][]
  onSave: (body: Schemas["UpdateUserRequest"]) => Promise<void>
  onCancel: () => void
}) {
  const [name, setName] = React.useState(user.name)
  const [role, setRole] = React.useState(user.role as Role)
  const [clientId, setClientId] = React.useState(user.clientId ?? "")
  const [disabled, setDisabled] = React.useState(Boolean(user.disabledAt))
  const [pending, setPending] = React.useState(false)
  const [error, setError] = React.useState<string | null>(null)

  async function submit(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
    if (role === "CLIENT" && !clientId) return setError("Selecciona el cliente al que pertenece")
    const body: Schemas["UpdateUserRequest"] = {}
    if (name.trim() !== user.name) body.name = name.trim()
    if (role !== user.role) body.role = role
    if (role === "CLIENT" && clientId !== (user.clientId ?? "")) body.clientId = clientId
    if (disabled !== Boolean(user.disabledAt)) body.disabled = disabled
    if (Object.keys(body).length === 0) return onCancel()
    setPending(true)
    try {
      await onSave(body)
    } catch (err) {
      setError(userErrorMessage(err))
    } finally {
      setPending(false)
    }
  }

  return (
    <form className="space-y-4" onSubmit={(e) => void submit(e)}>
      <DialogHeader>
        <DialogTitle>Editar usuario</DialogTitle>
        <DialogDescription>{user.email}</DialogDescription>
      </DialogHeader>
      <Field id="user-name" label="Nombre">
        <Input id="user-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={120} required />
      </Field>
      <Field id="user-role" label="Rol" hint={isSelf ? "Si te quitas el rol Administrador perderás acceso a esta página." : undefined}>
        <NativeSelect id="user-role" value={role} onChange={(e) => setRole(e.target.value as Role)}>
          {ROLES.map((r) => (
            <option key={r} value={r}>
              {ROLE_LABEL[r]}
            </option>
          ))}
        </NativeSelect>
      </Field>
      {role === "CLIENT" && (
        <Field id="user-client" label="Cliente">
          <NativeSelect id="user-client" value={clientId} onChange={(e) => setClientId(e.target.value)}>
            <option value="">Selecciona…</option>
            {clients.map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
          </NativeSelect>
        </Field>
      )}
      {!isSelf && (
        <div className="flex items-center gap-3">
          <Switch id="user-disabled" checked={disabled} onCheckedChange={setDisabled} />
          <label htmlFor="user-disabled" className="text-sm">
            Cuenta desactivada
          </label>
        </div>
      )}
      <FormError message={error} />
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onCancel}>
          Cancelar
        </Button>
        <Button type="submit" disabled={!name.trim() || pending}>
          {pending && <Loader2 className="animate-spin" aria-hidden />}
          Guardar
        </Button>
      </DialogFooter>
    </form>
  )
}
