import * as React from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Building2, Loader2, MoreHorizontal, Pencil, Plus, Trash2, UserMinus, UserPlus, Users } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, useAreas, useSession, useUsers } from "@/components/admin/catalog"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { Field, FormError } from "@/components/admin/field"
import { NativeSelect } from "@/components/admin/native-select"
import { ErrorPanel, LoadingRows, QueryState } from "@/components/admin/query-state"
import { PageHeader } from "@/components/layout/page-header"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Sheet, SheetContent, SheetDescription, SheetHeader, SheetTitle } from "@/components/ui/sheet"
import { Textarea } from "@/components/ui/textarea"

type Area = Schemas["AreaView"]

export function AreasPage() {
  const me = useSession()
  const isAdmin = me?.role === "ADMIN"
  const qc = useQueryClient()
  const areas = useAreas()
  const [editing, setEditing] = React.useState<Area | "new" | null>(null)
  const [deleting, setDeleting] = React.useState<Area | null>(null)
  const [members, setMembers] = React.useState<Area | null>(null)

  const del = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/areas/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.areas })
      toast.success("Área eliminada")
    },
  })

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="A · Organización"
        title="Áreas"
        description="Equipos de la organización y sus integrantes. Los procesos con áreas solo los ven sus miembros."
        actions={
          isAdmin && (
            <Button onClick={() => setEditing("new")}>
              <Plus aria-hidden /> Nueva área
            </Button>
          )
        }
      />
      <QueryState
        query={areas}
        isEmpty={(d) => d.length === 0}
        empty={{ icon: <Building2 className="h-5 w-5" />, title: "Sin áreas", description: "Crea áreas para agrupar personas y procesos." }}
      >
        {(items) => (
          <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
            {items.map((a) => (
              <li key={a.id} className="flex flex-col gap-2 rounded-lg border border-border bg-elevated p-4">
                <div className="flex items-start gap-2">
                  <div className="min-w-0 flex-1">
                    <h3 className="truncate font-semibold">{a.name}</h3>
                    {a.description && <p className="line-clamp-2 text-sm text-fg-muted">{a.description}</p>}
                  </div>
                  {isAdmin && (
                    <DropdownMenu>
                      <DropdownMenuTrigger asChild>
                        <Button variant="ghost" size="icon-sm" aria-label={`Acciones de ${a.name}`}>
                          <MoreHorizontal aria-hidden />
                        </Button>
                      </DropdownMenuTrigger>
                      <DropdownMenuContent align="end">
                        <DropdownMenuItem onSelect={() => setEditing(a)}>
                          <Pencil aria-hidden /> Editar
                        </DropdownMenuItem>
                        <DropdownMenuItem className="text-danger" onSelect={() => setDeleting(a)}>
                          <Trash2 aria-hidden /> Eliminar
                        </DropdownMenuItem>
                      </DropdownMenuContent>
                    </DropdownMenu>
                  )}
                </div>
                <div className="mt-auto flex items-center gap-3 font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
                  <span>{a.memberCount} miembros</span>
                  <span>{a.processCount} procesos</span>
                  <Button variant="link" size="sm" className="ml-auto h-auto p-0 text-xs normal-case" onClick={() => setMembers(a)}>
                    <Users aria-hidden /> Miembros
                  </Button>
                </div>
              </li>
            ))}
          </ul>
        )}
      </QueryState>

      <AreaDialog area={editing} onClose={() => setEditing(null)} />
      <MembersSheet area={members} canEdit={isAdmin} onClose={() => setMembers(null)} />
      <ConfirmDialog
        open={Boolean(deleting)}
        onOpenChange={(o) => !o && setDeleting(null)}
        title="Eliminar área"
        description={deleting ? `Se eliminará «${deleting.name}». Los procesos de esta área dejarán de estar restringidos a ella.` : undefined}
        onConfirm={() => del.mutateAsync(deleting?.id ?? "")}
      />
    </div>
  )
}

function AreaDialog({ area, onClose }: { area: Area | "new" | null; onClose: () => void }) {
  return (
    <Dialog open={area !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-md">{area !== null && <AreaForm area={area === "new" ? null : area} onDone={onClose} />}</DialogContent>
    </Dialog>
  )
}

function AreaForm({ area, onDone }: { area: Area | null; onDone: () => void }) {
  const qc = useQueryClient()
  const [name, setName] = React.useState(area?.name ?? "")
  const [description, setDescription] = React.useState(area?.description ?? "")
  const save = useMutation({
    mutationFn: () => {
      const body = { name: name.trim(), description: description.trim() || null }
      return area ? unwrap(api.PUT("/api/areas/{id}", { params: { path: { id: area.id } }, body })) : unwrap(api.POST("/api/areas", { body }))
    },
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.areas })
      toast.success(area ? "Área actualizada" : "Área creada")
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
        <DialogTitle>{area ? "Editar área" : "Nueva área"}</DialogTitle>
      </DialogHeader>
      <Field id="area-name" label="Nombre">
        <Input id="area-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required autoFocus />
      </Field>
      <Field id="area-description" label="Descripción">
        <Textarea id="area-description" value={description} onChange={(e) => setDescription(e.target.value)} rows={3} maxLength={2000} />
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

function MembersSheet({ area, canEdit, onClose }: { area: Area | null; canEdit: boolean; onClose: () => void }) {
  return (
    <Sheet open={area !== null} onOpenChange={(o) => !o && onClose()}>
      <SheetContent className="w-full overflow-y-auto sm:max-w-md">
        {area && (
          <>
            <SheetHeader>
              <SheetTitle>Miembros de {area.name}</SheetTitle>
              <SheetDescription>Quienes pertenecen al área ven sus procesos restringidos.</SheetDescription>
            </SheetHeader>
            <MembersPanel area={area} canEdit={canEdit} />
          </>
        )}
      </SheetContent>
    </Sheet>
  )
}

function MembersPanel({ area, canEdit }: { area: Area; canEdit: boolean }) {
  const qc = useQueryClient()
  const members = useQuery({
    queryKey: qk.areaMembers(area.id),
    queryFn: () => unwrap(api.GET("/api/areas/{id}/members", { params: { path: { id: area.id } } })).then((r) => r.items),
  })
  const users = useUsers(canEdit)
  const [userId, setUserId] = React.useState("")
  const refresh = () => {
    void qc.invalidateQueries({ queryKey: qk.areaMembers(area.id) })
    void qc.invalidateQueries({ queryKey: qk.areas })
    void qc.invalidateQueries({ queryKey: qk.users })
  }
  const add = useMutation({
    mutationFn: () => unwrap(api.POST("/api/areas/{id}/members", { params: { path: { id: area.id } }, body: { userId } })),
    onSuccess: () => {
      setUserId("")
      refresh()
      toast.success("Miembro agregado")
    },
  })
  const remove = useMutation({
    mutationFn: (uid: string) => unwrap(api.DELETE("/api/areas/{id}/members/{user_id}", { params: { path: { id: area.id, user_id: uid } } })),
    onSuccess: () => {
      refresh()
      toast.success("Miembro quitado")
    },
  })
  const memberIds = new Set(members.data?.map((m) => m.userId))
  const candidates = (users.data ?? []).filter((u) => !memberIds.has(u.id) && u.role !== "CLIENT" && !u.disabledAt)

  return (
    <div className="space-y-4 px-4 pb-6">
      {canEdit && (
        <form
          className="flex gap-2"
          onSubmit={(e) => {
            e.preventDefault()
            if (userId) add.mutate()
          }}
        >
          <NativeSelect aria-label="Persona a agregar" value={userId} onChange={(e) => setUserId(e.target.value)}>
            <option value="">Agregar persona…</option>
            {candidates.map((u) => (
              <option key={u.id} value={u.id}>
                {u.name} · {u.email}
              </option>
            ))}
          </NativeSelect>
          <Button type="submit" size="icon" disabled={!userId || add.isPending} aria-label="Agregar miembro">
            {add.isPending ? <Loader2 className="animate-spin" aria-hidden /> : <UserPlus aria-hidden />}
          </Button>
        </form>
      )}
      {members.isPending ? (
        <LoadingRows rows={3} />
      ) : members.error ? (
        <ErrorPanel error={members.error} onRetry={() => void members.refetch()} />
      ) : members.data.length === 0 ? (
        <p className="py-6 text-center text-sm text-fg-muted">El área no tiene miembros todavía.</p>
      ) : (
        <ul className="divide-y divide-border rounded-md border border-border">
          {members.data.map((m) => (
            <li key={m.userId} className="flex items-center gap-3 px-3 py-2">
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium">{m.name}</p>
                <p className="truncate text-xs text-fg-muted">{m.email}</p>
              </div>
              {canEdit && (
                <Button variant="ghost" size="icon-sm" aria-label={`Quitar a ${m.name}`} disabled={remove.isPending} onClick={() => remove.mutate(m.userId)}>
                  <UserMinus aria-hidden />
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}
