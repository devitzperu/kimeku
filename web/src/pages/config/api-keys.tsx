import * as React from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { KeyRound, Loader2, Plus, XCircle } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, type Role, useSession } from "@/components/admin/catalog"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { Field, FormError } from "@/components/admin/field"
import { relativeTime } from "@/components/admin/format"
import { QueryState } from "@/components/admin/query-state"
import { SecretOnce } from "@/components/admin/secret-once"
import { PageHeader } from "@/components/layout/page-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Checkbox } from "@/components/ui/checkbox"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Switch } from "@/components/ui/switch"
import { Table, TableBody, TableCell, TableHead, TableHeader, TableRow } from "@/components/ui/table"
import { formatDate, formatDateTime } from "@/lib/utils"

type ApiKey = Schemas["ApiKeyView"]

/** Scopes de `kimeku_authz::Scope`, con su descripción. */
export const SCOPES = [
  { id: "read:processes", label: "Leer procesos y catálogos" },
  { id: "write:processes", label: "Crear y editar procesos" },
  { id: "read:bitacora", label: "Leer bitácora" },
  { id: "write:bitacora", label: "Escribir en la bitácora" },
  { id: "read:historial", label: "Leer historial de ejecuciones" },
  { id: "write:historial", label: "Registrar ejecuciones" },
  { id: "read:todos", label: "Leer actividades" },
  { id: "write:todos", label: "Crear y editar actividades" },
  { id: "read:flows", label: "Leer flujos" },
  { id: "write:flows", label: "Editar flujos" },
  { id: "execute:flows", label: "Ejecutar flujos" },
  { id: "read:files", label: "Descargar archivos" },
  { id: "write:files", label: "Subir archivos" },
  { id: "admin", label: "Administración (todo)" },
] as const

/** Igual que `Scope::allowed_for_role` del servidor. */
export function scopeAllowedForRole(scope: string, role: Role): boolean {
  if (role === "ADMIN") return true
  if (role === "EDITOR") return scope !== "admin"
  if (role === "VIEWER") return scope.startsWith("read:")
  return false
}

function keyStatus(k: ApiKey, now = Date.now()): { label: string; variant: "success" | "outline" | "warning" } {
  if (k.revokedAt) return { label: "Revocada", variant: "outline" }
  if (k.expiresAt && new Date(k.expiresAt).getTime() <= now) return { label: "Caducada", variant: "warning" }
  return { label: "Activa", variant: "success" }
}

export function ApiKeysPage() {
  const me = useSession()
  const isAdmin = me?.role === "ADMIN"
  const qc = useQueryClient()
  const [all, setAll] = React.useState(false)
  const [creating, setCreating] = React.useState(false)
  const [revoking, setRevoking] = React.useState<ApiKey | null>(null)
  const keys = useQuery({
    queryKey: qk.apiKeys(all),
    queryFn: () => unwrap(api.GET("/api/api-keys", { params: { query: { all: all || undefined } } })),
  })
  const revoke = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/api-keys/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: ["api-keys"] })
      toast.success("API key revocada")
    },
  })

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="G · Configuración"
        title="API Keys"
        description="Claves para integraciones, con permisos limitados (scopes) y caducidad. Nunca dan más de lo que permite tu rol."
        actions={
          <Button onClick={() => setCreating(true)}>
            <Plus aria-hidden /> Nueva API key
          </Button>
        }
      />
      {isAdmin && (
        <div className="flex items-center gap-2">
          <Switch id="keys-all" checked={all} onCheckedChange={setAll} />
          <label htmlFor="keys-all" className="text-sm">
            Ver las claves de toda la organización
          </label>
        </div>
      )}
      <QueryState
        query={keys}
        isEmpty={(d) => d.length === 0}
        empty={{ icon: <KeyRound className="h-5 w-5" />, title: "Sin API keys", description: "Crea una clave para integraciones. Se muestra una sola vez." }}
      >
        {(items) => (
          <div className="rounded-lg border border-border bg-elevated">
            <Table>
              <TableHeader>
                <TableRow>
                  <TableHead>Nombre</TableHead>
                  <TableHead>Scopes</TableHead>
                  <TableHead className="hidden md:table-cell">Último uso</TableHead>
                  <TableHead className="hidden md:table-cell">Caduca</TableHead>
                  <TableHead>Estado</TableHead>
                  <TableHead className="w-10">
                    <span className="sr-only">Acciones</span>
                  </TableHead>
                </TableRow>
              </TableHeader>
              <TableBody>
                {items.map((k) => {
                  const st = keyStatus(k)
                  return (
                    <TableRow key={k.id}>
                      <TableCell>
                        <p className="font-medium">{k.name}</p>
                        <p className="font-mono text-xs text-fg-muted">
                          {k.prefix}…{all && ` · ${k.userName}`}
                          {k.legacy && " · heredada"}
                        </p>
                      </TableCell>
                      <TableCell>
                        <div className="flex max-w-xs flex-wrap gap-1">
                          {k.scopes.map((s) => (
                            <Badge key={s} variant="outline" className="normal-case">
                              {s}
                            </Badge>
                          ))}
                        </div>
                      </TableCell>
                      <TableCell className="hidden text-xs text-fg-muted md:table-cell">{k.lastUsedAt ? relativeTime(k.lastUsedAt) : "Nunca"}</TableCell>
                      <TableCell className="hidden text-xs text-fg-muted md:table-cell" title={formatDateTime(k.expiresAt)}>
                        {k.expiresAt ? formatDate(k.expiresAt) : "Sin caducidad"}
                      </TableCell>
                      <TableCell>
                        <Badge variant={st.variant}>{st.label}</Badge>
                      </TableCell>
                      <TableCell>
                        {!k.revokedAt && (isAdmin || k.userId === me?.id) && (
                          <Button variant="ghost" size="icon-sm" aria-label={`Revocar ${k.name}`} onClick={() => setRevoking(k)}>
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
        <DialogContent className="max-h-[90vh] max-w-lg overflow-y-auto">
          {creating && me && <CreateKeyForm role={me.role} onDone={() => setCreating(false)} />}
        </DialogContent>
      </Dialog>
      <ConfirmDialog
        open={revoking !== null}
        onOpenChange={(o) => !o && setRevoking(null)}
        title="Revocar API key"
        description={revoking ? `«${revoking.name}» dejará de funcionar de inmediato.` : undefined}
        confirmLabel="Revocar"
        onConfirm={() => revoke.mutateAsync(revoking?.id ?? "")}
      />
    </div>
  )
}

export function CreateKeyForm({ role, onDone }: { role: Role; onDone: () => void }) {
  const qc = useQueryClient()
  const allowed = SCOPES.filter((s) => scopeAllowedForRole(s.id, role))
  const [name, setName] = React.useState("")
  const [scopes, setScopes] = React.useState<string[]>([])
  const [expires, setExpires] = React.useState("")
  const [error, setError] = React.useState<string | null>(null)
  const [created, setCreated] = React.useState<Schemas["CreatedKey"] | null>(null)
  const [today] = React.useState(() => new Date().toISOString().slice(0, 10))
  const create = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST("/api/api-keys", {
          body: { name: name.trim(), scopes, expiresAt: expires ? new Date(`${expires}T23:59:59`).toISOString() : null },
        }),
      ),
    meta: { silentError: true },
    onSuccess: (res) => {
      setCreated(res)
      void qc.invalidateQueries({ queryKey: ["api-keys"] })
    },
    onError: (err) => setError(errorMessage(err)),
  })

  if (created) {
    return (
      <div className="space-y-4">
        <DialogHeader>
          <DialogTitle>API key creada</DialogTitle>
          <DialogDescription>«{created.name}». Úsala en la cabecera `Authorization: Bearer`.</DialogDescription>
        </DialogHeader>
        <SecretOnce label="API key" value={created.key} />
        <DialogFooter>
          <Button onClick={onDone}>Listo</Button>
        </DialogFooter>
      </div>
    )
  }

  function submit(e: React.FormEvent) {
    e.preventDefault()
    setError(null)
    if (!name.trim()) return setError("Ponle un nombre a la clave")
    if (scopes.length === 0) return setError("Selecciona al menos un scope")
    if (expires && (expires <= today || expires > "2100-12-31")) return setError("La caducidad debe ser una fecha futura (antes de 2101)")
    create.mutate()
  }

  return (
    <form className="space-y-4" onSubmit={submit}>
      <DialogHeader>
        <DialogTitle>Nueva API key</DialogTitle>
        <DialogDescription>Solo puedes conceder los scopes que permite tu rol.</DialogDescription>
      </DialogHeader>
      <Field id="key-name" label="Nombre">
        <Input id="key-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={100} placeholder="p. ej. Integración ERP" autoFocus />
      </Field>
      <fieldset className="space-y-2">
        <legend className="text-sm font-medium">Scopes</legend>
        <div className="grid gap-1.5 sm:grid-cols-2">
          {allowed.map((s) => {
            const id = `scope-${s.id.replace(":", "-")}`
            return (
              <div key={s.id} className="flex items-start gap-2">
                <Checkbox
                  id={id}
                  checked={scopes.includes(s.id)}
                  onCheckedChange={(v) => setScopes((cur) => (v ? [...cur, s.id] : cur.filter((x) => x !== s.id)))}
                />
                <label htmlFor={id} className="text-xs leading-tight">
                  <span className="font-mono">{s.id}</span>
                  <span className="block text-fg-muted">{s.label}</span>
                </label>
              </div>
            )
          })}
        </div>
      </fieldset>
      <Field id="key-expires" label="Caduca (opcional)" hint="Sin fecha, la clave no caduca. Recomendado: 90 días.">
        <Input id="key-expires" type="date" min={today} max="2100-12-31" value={expires} onChange={(e) => setExpires(e.target.value)} />
      </Field>
      <FormError message={error} />
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onDone}>
          Cancelar
        </Button>
        <Button type="submit" disabled={create.isPending}>
          {create.isPending && <Loader2 className="animate-spin" aria-hidden />}
          Crear
        </Button>
      </DialogFooter>
    </form>
  )
}
