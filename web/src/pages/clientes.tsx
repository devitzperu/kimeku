import * as React from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useParams } from "@tanstack/react-router"
import { ArrowLeft, Loader2, MoreHorizontal, Pencil, Plus, Trash2, UserPlus, Users } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, useClients, useSession } from "@/components/admin/catalog"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { Field, FormError } from "@/components/admin/field"
import { ErrorPanel, LoadingRows, QueryState } from "@/components/admin/query-state"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { Textarea } from "@/components/ui/textarea"
import { formatDate } from "@/lib/utils"

type Client = Schemas["ClientView"]

function useDeleteClient(onDone?: () => void) {
  const qc = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/clients/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.clients })
      toast.success("Cliente eliminado")
      onDone?.()
    },
  })
}

export function ClientesPage() {
  const me = useSession()
  const isAdmin = me?.role === "ADMIN"
  const clients = useClients()
  const [editing, setEditing] = React.useState<Client | "new" | null>(null)
  const [deleting, setDeleting] = React.useState<Client | null>(null)
  const del = useDeleteClient()

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="C · Organización"
        title="Clientes"
        description="Clientes, sus usuarios del portal y lo que se comparte con ellos."
        actions={
          isAdmin && (
            <Button onClick={() => setEditing("new")}>
              <Plus aria-hidden /> Nuevo cliente
            </Button>
          )
        }
      />
      <QueryState
        query={clients}
        isEmpty={(d) => d.length === 0}
        empty={{ icon: <Users className="h-5 w-5" />, title: "Sin clientes", description: "Registra un cliente para compartirle procesos y actividades por el portal." }}
      >
        {(items) => (
          <div className="rounded-lg border border-border bg-elevated">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Cliente</TableHead>
                  <TableHead className="text-right">Usuarios</TableHead>
                  <TableHead className="text-right">Procesos</TableHead>
                  <TableHead className="hidden md:table-cell">Creado</TableHead>
                  <TableHead className="w-10">
                    <span className="sr-only">Acciones</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((c) => (
                  <TableRow key={c.id}>
                    <TableCell>
                      <Link to="/clientes/$id" params={{ id: c.id }} className="font-medium hover:underline">
                        {c.name}
                      </Link>
                      {c.description && <p className="line-clamp-1 text-xs text-fg-muted">{c.description}</p>}
                    </TableCell>
                    <TableCell className="text-right font-mono text-xs">{c.userCount}</TableCell>
                    <TableCell className="text-right font-mono text-xs">{c.processCount}</TableCell>
                    <TableCell className="hidden text-xs text-fg-muted md:table-cell">{formatDate(c.createdAt)}</TableCell>
                    <TableCell>
                      {isAdmin && (
                        <DropdownMenu>
                          <DropdownMenuTrigger asChild>
                            <Button variant="ghost" size="icon-sm" aria-label={`Acciones de ${c.name}`}>
                              <MoreHorizontal aria-hidden />
                            </Button>
                          </DropdownMenuTrigger>
                          <DropdownMenuContent align="end">
                            <DropdownMenuItem onSelect={() => setEditing(c)}>
                              <Pencil aria-hidden /> Editar
                            </DropdownMenuItem>
                            <DropdownMenuItem className="text-danger" onSelect={() => setDeleting(c)}>
                              <Trash2 aria-hidden /> Eliminar
                            </DropdownMenuItem>
                          </DropdownMenuContent>
                        </DropdownMenu>
                      )}
                    </TableCell>
                  </TableRow>
                ))}
              </TableBody>
            </Table>
          </div>
        )}
      </QueryState>
      <ClientDialog client={editing} onClose={() => setEditing(null)} />
      <ConfirmDialog
        open={Boolean(deleting)}
        onOpenChange={(o) => !o && setDeleting(null)}
        title="Eliminar cliente"
        description={deleting ? `Se eliminará «${deleting.name}». No es posible si tiene usuarios del portal.` : undefined}
        onConfirm={() => del.mutateAsync(deleting?.id ?? "")}
      />
    </div>
  )
}

function ClientDialog({ client, onClose }: { client: Client | "new" | null; onClose: () => void }) {
  return (
    <Dialog open={client !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-md" aria-describedby={undefined}>
        {client !== null && <ClientForm client={client === "new" ? null : client} onDone={onClose} />}
      </DialogContent>
    </Dialog>
  )
}

function ClientForm({ client, onDone }: { client: Client | null; onDone: () => void }) {
  const qc = useQueryClient()
  const [name, setName] = React.useState(client?.name ?? "")
  const [description, setDescription] = React.useState(client?.description ?? "")
  const save = useMutation({
    mutationFn: () => {
      const body = { name: name.trim(), description: description.trim() || null }
      return client ? unwrap(api.PUT("/api/clients/{id}", { params: { path: { id: client.id } }, body })) : unwrap(api.POST("/api/clients", { body }))
    },
    meta: { silentError: true },
    onSuccess: (saved) => {
      void qc.invalidateQueries({ queryKey: qk.clients })
      qc.setQueryData(qk.client(saved.id), saved)
      toast.success(client ? "Cliente actualizado" : "Cliente creado")
      onDone()
    },
  })
  return (
    <form
      className="space-y-4"
      onSubmit={(e) => {
        e.preventDefault()
        if (name.trim()) save.mutate()
      }}
    >
      <DialogHeader>
        <DialogTitle>{client ? "Editar cliente" : "Nuevo cliente"}</DialogTitle>
      </DialogHeader>
      <Field id="client-name" label="Nombre">
        <Input id="client-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required autoFocus />
      </Field>
      <Field id="client-description" label="Descripción">
        <Textarea id="client-description" value={description} onChange={(e) => setDescription(e.target.value)} rows={3} maxLength={2000} />
      </Field>
      <FormError message={save.error ? errorMessage(save.error) : null} />
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onDone}>
          Cancelar
        </Button>
        <Button type="submit" disabled={!name.trim() || save.isPending}>
          {save.isPending && <Loader2 className="animate-spin" aria-hidden />}
          Guardar
        </Button>
      </DialogFooter>
    </form>
  )
}

export function ClienteDetailPage() {
  const { id = "" } = useParams({ strict: false })
  const me = useSession()
  const isAdmin = me?.role === "ADMIN"
  const navigate = useNavigate()
  const [editing, setEditing] = React.useState(false)
  const [deleting, setDeleting] = React.useState(false)
  const client = useQuery({ queryKey: qk.client(id), queryFn: () => unwrap(api.GET("/api/clients/{id}", { params: { path: { id } } })) })
  const users = useQuery({
    queryKey: qk.clientUsers(id),
    queryFn: () => unwrap(api.GET("/api/clients/{id}/users", { params: { path: { id } } })).then((r) => r.items),
    enabled: client.isSuccess,
  })
  const del = useDeleteClient(() => void navigate({ to: "/clientes" }))

  const back = (
    <Button asChild variant="ghost" size="sm" className="-ml-3">
      <Link to="/clientes">
        <ArrowLeft className="h-3.5 w-3.5" aria-hidden />
        <span className="font-mono text-[11px] uppercase tracking-wider">Clientes</span>
      </Link>
    </Button>
  )
  if (client.isPending) return <div className="space-y-4">{back}<LoadingRows rows={3} /></div>
  if (client.error) return <div className="space-y-4">{back}<ErrorPanel error={client.error} onRetry={() => void client.refetch()} /></div>
  const c = client.data

  return (
    <div className="space-y-6 animate-fade-in">
      {back}
      <PageHeader
        ribbon="C · Cliente"
        title={c.name}
        description={c.description ?? undefined}
        actions={
          isAdmin && (
            <>
              <Button asChild variant="outline" size="sm">
                <Link to="/configuracion/invitaciones">
                  <UserPlus aria-hidden /> Invitar usuario
                </Link>
              </Button>
              <Button variant="outline" size="icon-sm" aria-label="Editar" onClick={() => setEditing(true)}>
                <Pencil aria-hidden />
              </Button>
              <Button variant="outline" size="icon-sm" aria-label="Eliminar" onClick={() => setDeleting(true)}>
                <Trash2 aria-hidden />
              </Button>
            </>
          )
        }
      />
      <div className="flex gap-6 font-mono text-[10px] uppercase tracking-widest text-fg-subtle">
        <span>{c.userCount} usuarios</span>
        <span>{c.processCount} procesos compartidos</span>
        <span>Creado {formatDate(c.createdAt)}</span>
      </div>
      <section className="space-y-3" aria-label="Usuarios del portal">
        <h2 className="text-sm font-semibold">Usuarios del portal</h2>
        {users.isPending ? (
          <LoadingRows rows={2} />
        ) : users.error ? (
          <ErrorPanel error={users.error} onRetry={() => void users.refetch()} />
        ) : users.data.length === 0 ? (
          <EmptyState icon={<Users className="h-5 w-5" />} title="Sin usuarios" description="Invita a alguien del cliente con el rol Cliente para que vea el portal." />
        ) : (
          <ul className="divide-y divide-border rounded-md border border-border bg-elevated">
            {users.data.map((u) => (
              <li key={u.id} className="flex items-center gap-3 px-3 py-2">
                <div className="min-w-0 flex-1">
                  <p className="truncate text-sm font-medium">{u.name}</p>
                  <p className="truncate text-xs text-fg-muted">{u.email}</p>
                </div>
                {u.disabled && <Badge variant="outline">Desactivado</Badge>}
                <span className="text-xs text-fg-subtle">{formatDate(u.createdAt)}</span>
              </li>
            ))}
          </ul>
        )}
      </section>
      <ClientDialog client={editing ? c : null} onClose={() => setEditing(false)} />
      <ConfirmDialog
        open={deleting}
        onOpenChange={setDeleting}
        title="Eliminar cliente"
        description={`Se eliminará «${c.name}». No es posible si tiene usuarios del portal.`}
        onConfirm={() => del.mutateAsync(c.id)}
      />
    </div>
  )
}
