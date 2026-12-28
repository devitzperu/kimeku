import * as React from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { ArrowDown, ArrowUp, ChevronRight, GitBranch, Loader2, Move, Pencil, Plus, Trash2, User } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { qk, useSession, useUsers } from "@/components/admin/catalog"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { Field, FormError } from "@/components/admin/field"
import { NativeSelect } from "@/components/admin/native-select"
import { QueryState } from "@/components/admin/query-state"
import { PageHeader } from "@/components/layout/page-header"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { cn } from "@/lib/utils"

type OrgNode = Schemas["OrgNodeView"]
type TreeNode = OrgNode & { children: TreeNode[] }

/** Arma el árbol a partir de la lista plana (parentId + position). Los huérfanos quedan en la raíz. */
export function buildOrgTree(nodes: OrgNode[]): TreeNode[] {
  const map = new Map<string, TreeNode>(nodes.map((n) => [n.id, { ...n, children: [] }]))
  const roots: TreeNode[] = []
  for (const n of map.values()) {
    const parent = n.parentId ? map.get(n.parentId) : undefined
    if (parent) parent.children.push(n)
    else roots.push(n)
  }
  const sort = (list: TreeNode[]) => {
    list.sort((a, b) => a.position - b.position || a.name.localeCompare(b.name))
    list.forEach((c) => sort(c.children))
  }
  sort(roots)
  return roots
}

function descendantIds(node: TreeNode): Set<string> {
  const out = new Set<string>([node.id])
  const walk = (n: TreeNode) => n.children.forEach((c) => (out.add(c.id), walk(c)))
  walk(node)
  return out
}

type Editing = { mode: "create"; parentId: string | null } | { mode: "edit"; node: OrgNode } | { mode: "move"; node: TreeNode }

export function OrganigramaPage() {
  const me = useSession()
  const isAdmin = me?.role === "ADMIN"
  const qc = useQueryClient()
  const nodes = useQuery({ queryKey: qk.orgNodes, queryFn: () => unwrap(api.GET("/api/org-nodes")).then((r) => r.items) })
  const [editing, setEditing] = React.useState<Editing | null>(null)
  const [deleting, setDeleting] = React.useState<OrgNode | null>(null)
  const tree = React.useMemo(() => buildOrgTree(nodes.data ?? []), [nodes.data])

  const move = useMutation({
    mutationFn: ({ id, parentId, position }: { id: string; parentId: string | null; position: number }) =>
      unwrap(api.POST("/api/org-nodes/{id}/move", { params: { path: { id } }, body: { parentId, position } })),
    onSuccess: () => void qc.invalidateQueries({ queryKey: qk.orgNodes }),
  })
  const del = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/org-nodes/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.orgNodes })
      toast.success("Nodo eliminado")
    },
  })

  const ctx: NodeCtx = {
    isAdmin,
    onAdd: (parentId) => setEditing({ mode: "create", parentId }),
    onEdit: (node) => setEditing({ mode: "edit", node }),
    onMove: (node) => setEditing({ mode: "move", node }),
    onDelete: setDeleting,
    onShift: (node, siblings, delta) => {
      const idx = siblings.findIndex((s) => s.id === node.id)
      const target = idx + delta
      if (target < 0 || target >= siblings.length) return
      move.mutate({ id: node.id, parentId: node.parentId ?? null, position: target })
    },
    busy: move.isPending,
  }

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="B · Organización"
        title="Organigrama"
        description="Cómo se organiza la empresa: cargos, áreas y responsables. Define quién ve las actividades de quién en la vista de equipo."
        actions={
          isAdmin && (
            <Button onClick={() => setEditing({ mode: "create", parentId: null })}>
              <Plus aria-hidden /> Nodo raíz
            </Button>
          )
        }
      />
      <QueryState
        query={nodes}
        isEmpty={(d) => d.length === 0}
        empty={{ icon: <GitBranch className="h-5 w-5" />, title: "Organigrama vacío", description: "Agrega el primer nodo para empezar a dibujar la estructura." }}
      >
        {() => (
          <ul aria-label="Organigrama" className="space-y-1 rounded-lg border border-border bg-elevated p-3">
            {tree.map((n) => (
              <NodeItem key={n.id} node={n} siblings={tree} depth={0} ctx={ctx} />
            ))}
          </ul>
        )}
      </QueryState>
      <NodeDialog editing={editing} nodes={nodes.data ?? []} tree={tree} onClose={() => setEditing(null)} />
      <ConfirmDialog
        open={Boolean(deleting)}
        onOpenChange={(o) => !o && setDeleting(null)}
        title="Eliminar nodo"
        description={deleting ? `Se eliminará «${deleting.name}». Sus subordinados pasan a depender del nodo superior.` : undefined}
        onConfirm={() => del.mutateAsync(deleting?.id ?? "")}
      />
    </div>
  )
}

type NodeCtx = {
  isAdmin: boolean
  busy: boolean
  onAdd: (parentId: string) => void
  onEdit: (n: OrgNode) => void
  onMove: (n: TreeNode) => void
  onDelete: (n: OrgNode) => void
  onShift: (n: TreeNode, siblings: TreeNode[], delta: number) => void
}

function NodeItem({ node, siblings, depth, ctx }: { node: TreeNode; siblings: TreeNode[]; depth: number; ctx: NodeCtx }) {
  const [open, setOpen] = React.useState(true)
  const idx = siblings.indexOf(node)
  return (
    <li>
      <div className="group flex items-center gap-2 rounded-md px-2 py-1.5 hover:bg-muted" style={{ paddingLeft: depth * 20 + 8 }}>
        <button
          type="button"
          onClick={() => setOpen((o) => !o)}
          aria-expanded={node.children.length ? open : undefined}
          className={cn("text-fg-subtle", !node.children.length && "invisible")}
          aria-label={open ? `Contraer ${node.name}` : `Expandir ${node.name}`}
        >
          <ChevronRight className={cn("h-3.5 w-3.5 transition-transform", open && "rotate-90")} aria-hidden />
        </button>
        <div className="min-w-0 flex-1">
          <span className="text-sm font-medium">{node.name}</span>
          {node.title && <span className="ml-2 text-xs text-fg-muted">{node.title}</span>}
          {node.userName && (
            <span className="ml-2 inline-flex items-center gap-1 rounded-xs bg-accent-subtle px-1.5 py-0.5 text-[11px] text-accent">
              <User className="h-3 w-3" aria-hidden />
              {node.userName}
            </span>
          )}
        </div>
        {ctx.isAdmin && (
          <div className="flex items-center opacity-60 group-hover:opacity-100 group-focus-within:opacity-100">
            <Button variant="ghost" size="icon-sm" aria-label={`Subir ${node.name}`} disabled={ctx.busy || idx <= 0} onClick={() => ctx.onShift(node, siblings, -1)}>
              <ArrowUp aria-hidden />
            </Button>
            <Button variant="ghost" size="icon-sm" aria-label={`Bajar ${node.name}`} disabled={ctx.busy || idx >= siblings.length - 1} onClick={() => ctx.onShift(node, siblings, 1)}>
              <ArrowDown aria-hidden />
            </Button>
            <Button variant="ghost" size="icon-sm" aria-label={`Agregar debajo de ${node.name}`} onClick={() => ctx.onAdd(node.id)}>
              <Plus aria-hidden />
            </Button>
            <Button variant="ghost" size="icon-sm" aria-label={`Mover ${node.name}`} onClick={() => ctx.onMove(node)}>
              <Move aria-hidden />
            </Button>
            <Button variant="ghost" size="icon-sm" aria-label={`Editar ${node.name}`} onClick={() => ctx.onEdit(node)}>
              <Pencil aria-hidden />
            </Button>
            <Button variant="ghost" size="icon-sm" aria-label={`Eliminar ${node.name}`} onClick={() => ctx.onDelete(node)}>
              <Trash2 aria-hidden />
            </Button>
          </div>
        )}
      </div>
      {open && node.children.length > 0 && (
        <ul>
          {node.children.map((c) => (
            <NodeItem key={c.id} node={c} siblings={node.children} depth={depth + 1} ctx={ctx} />
          ))}
        </ul>
      )}
    </li>
  )
}

function NodeDialog({ editing, nodes, tree, onClose }: { editing: Editing | null; nodes: OrgNode[]; tree: TreeNode[]; onClose: () => void }) {
  return (
    <Dialog open={editing !== null} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-md" aria-describedby={undefined}>
        {editing?.mode === "move" ? (
          <MoveForm node={editing.node} nodes={nodes} tree={tree} onDone={onClose} />
        ) : editing ? (
          <NodeForm editing={editing} onDone={onClose} />
        ) : null}
      </DialogContent>
    </Dialog>
  )
}

function NodeForm({ editing, onDone }: { editing: Exclude<Editing, { mode: "move" }>; onDone: () => void }) {
  const qc = useQueryClient()
  const users = useUsers()
  const node = editing.mode === "edit" ? editing.node : null
  const [name, setName] = React.useState(node?.name ?? "")
  const [title, setTitle] = React.useState(node?.title ?? "")
  const [userId, setUserId] = React.useState(node?.userId ?? "")
  const save = useMutation({
    mutationFn: () => {
      const base = { name: name.trim(), title: title.trim() || null, userId: userId || null }
      return node
        ? unwrap(api.PUT("/api/org-nodes/{id}", { params: { path: { id: node.id } }, body: base }))
        : unwrap(api.POST("/api/org-nodes", { body: { ...base, parentId: editing.mode === "create" ? editing.parentId : null } }))
    },
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.orgNodes })
      toast.success(node ? "Nodo actualizado" : "Nodo creado")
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
        <DialogTitle>{node ? "Editar nodo" : "Nuevo nodo"}</DialogTitle>
      </DialogHeader>
      <Field id="node-name" label="Nombre" hint="Área, equipo o puesto (p. ej. «Operaciones»).">
        <Input id="node-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={200} required autoFocus />
      </Field>
      <Field id="node-title" label="Cargo">
        <Input id="node-title" value={title} onChange={(e) => setTitle(e.target.value)} maxLength={200} placeholder="p. ej. Jefa de operaciones" />
      </Field>
      <Field id="node-user" label="Persona vinculada" hint="Una persona solo puede estar en un nodo.">
        <NativeSelect id="node-user" value={userId} onChange={(e) => setUserId(e.target.value)}>
          <option value="">Sin persona</option>
          {(users.data ?? [])
            .filter((u) => u.role !== "CLIENT" && !u.isService)
            .map((u) => (
              <option key={u.id} value={u.id}>
                {u.name} · {u.email}
              </option>
            ))}
        </NativeSelect>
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

function MoveForm({ node, nodes, tree, onDone }: { node: TreeNode; nodes: OrgNode[]; tree: TreeNode[]; onDone: () => void }) {
  const qc = useQueryClient()
  const excluded = descendantIds(node)
  const [parentId, setParentId] = React.useState(node.parentId ?? "")
  const siblings = parentId ? (findNode(tree, parentId)?.children ?? []) : tree
  const maxPos = siblings.filter((s) => s.id !== node.id).length
  const [position, setPosition] = React.useState(String(Math.min(node.position, maxPos)))
  const move = useMutation({
    mutationFn: () =>
      unwrap(
        api.POST("/api/org-nodes/{id}/move", {
          params: { path: { id: node.id } },
          body: { parentId: parentId || null, position: Math.max(0, Math.min(Number(position) || 0, maxPos)) },
        }),
      ),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.orgNodes })
      toast.success("Nodo movido")
      onDone()
    },
  })
  return (
    <form
      className="space-y-4"
      onSubmit={(e) => {
        e.preventDefault()
        move.mutate()
      }}
    >
      <DialogHeader>
        <DialogTitle>Mover «{node.name}»</DialogTitle>
      </DialogHeader>
      <Field id="move-parent" label="Depende de">
        <NativeSelect id="move-parent" value={parentId} onChange={(e) => setParentId(e.target.value)}>
          <option value="">(raíz)</option>
          {nodes
            .filter((n) => !excluded.has(n.id))
            .map((n) => (
              <option key={n.id} value={n.id}>
                {n.name}
                {n.title ? ` · ${n.title}` : ""}
              </option>
            ))}
        </NativeSelect>
      </Field>
      <Field id="move-position" label="Posición" hint={`0 = primero; máximo ${maxPos}.`}>
        <Input id="move-position" type="number" min={0} max={maxPos} value={position} onChange={(e) => setPosition(e.target.value)} />
      </Field>
      <FormError message={move.error ? errorMessage(move.error) : null} />
      <DialogFooter>
        <Button type="button" variant="outline" onClick={onDone}>
          Cancelar
        </Button>
        <Button type="submit" disabled={move.isPending}>
          {move.isPending && <Loader2 className="animate-spin" aria-hidden />}
          Mover
        </Button>
      </DialogFooter>
    </form>
  )
}

function findNode(list: TreeNode[], id: string): TreeNode | null {
  for (const n of list) {
    if (n.id === id) return n
    const f = findNode(n.children, id)
    if (f) return f
  }
  return null
}
