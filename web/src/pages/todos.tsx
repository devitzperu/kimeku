import * as React from "react"
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { ListTodo, Loader2, Plus, Users } from "lucide-react"
import { toast } from "sonner"
import { api, unwrap } from "@/api/client"
import { qk, useProcesses, useSession, useTags, useUsers } from "@/components/admin/catalog"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { dayBoundary, fromLocalInput } from "@/components/admin/format"
import { NativeSelect } from "@/components/admin/native-select"
import { ErrorPanel, LoadingRows } from "@/components/admin/query-state"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { PushToggle } from "@/components/todos/push-toggle"
import { TodoDialog } from "@/components/todos/todo-dialog"
import { STATUS_META, type Todo, type TodoStatus, type TransitionAction } from "@/components/todos/todo-meta"
import { TodoRow } from "@/components/todos/todo-row"
import { TransitionDialog } from "@/components/todos/transition-dialog"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"

type Filters = { status: TodoStatus | ""; dueFrom: string; dueTo: string; tagId: string; processId: string }
const EMPTY_FILTERS: Filters = { status: "", dueFrom: "", dueTo: "", tagId: "", processId: "" }

/** Estado compartido de los diálogos (editar, transición, eliminar). */
function useTodoActions() {
  const qc = useQueryClient()
  const [editing, setEditing] = React.useState<Todo | null>(null)
  const [transition, setTransition] = React.useState<{ todo: Todo; action: TransitionAction } | null>(null)
  const [deleting, setDeleting] = React.useState<Todo | null>(null)
  const del = useMutation({
    mutationFn: (id: string) => unwrap(api.DELETE("/api/todos/{id}", { params: { path: { id } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.todos })
      toast.success("Actividad eliminada")
    },
  })
  const dialogs = (
    <>
      <TodoDialog open={Boolean(editing)} onOpenChange={(o) => !o && setEditing(null)} todo={editing} />
      <TransitionDialog todo={transition?.todo ?? null} action={transition?.action ?? null} onOpenChange={(o) => !o && setTransition(null)} />
      <ConfirmDialog
        open={Boolean(deleting)}
        onOpenChange={(o) => !o && setDeleting(null)}
        title="Eliminar actividad"
        description={deleting ? `Se eliminará «${deleting.title}». Queda registrado en la auditoría.` : undefined}
        onConfirm={() => del.mutateAsync(deleting?.id ?? "")}
      />
    </>
  )
  return {
    dialogs,
    onEdit: setEditing,
    onDelete: setDeleting,
    onTransition: (todo: Todo, action: TransitionAction) => setTransition({ todo, action }),
  }
}

export function TodosPage() {
  const [creating, setCreating] = React.useState(false)
  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="06 · Día a día"
        title="Actividades"
        description="Tareas del día a día y de proyectos, ligadas a sus procesos, con recurrencia y alarmas."
        actions={
          <Button onClick={() => setCreating(true)}>
            <Plus aria-hidden /> Nueva actividad
          </Button>
        }
      />
      <Tabs defaultValue="mine">
        <TabsList>
          <TabsTrigger value="mine">
            <ListTodo className="h-3.5 w-3.5" aria-hidden /> Mis actividades
          </TabsTrigger>
          <TabsTrigger value="team">
            <Users className="h-3.5 w-3.5" aria-hidden /> Equipo
          </TabsTrigger>
        </TabsList>
        <TabsContent value="mine" className="space-y-4 pt-4">
          <MyTodos />
        </TabsContent>
        <TabsContent value="team" className="pt-4">
          <TeamTodos />
        </TabsContent>
      </Tabs>
      <TodoDialog open={creating} onOpenChange={setCreating} />
    </div>
  )
}

function QuickAdd() {
  const qc = useQueryClient()
  const [title, setTitle] = React.useState("")
  const [due, setDue] = React.useState("")
  const quick = useMutation({
    mutationFn: () => unwrap(api.POST("/api/todos/quick", { body: { title: title.trim(), dueAt: fromLocalInput(due) } })),
    onSuccess: () => {
      setTitle("")
      setDue("")
      void qc.invalidateQueries({ queryKey: qk.todos })
      toast.success("Actividad agregada")
    },
  })
  return (
    <form
      className="flex flex-col gap-2 sm:flex-row"
      onSubmit={(e) => {
        e.preventDefault()
        if (title.trim()) quick.mutate()
      }}
    >
      <Label htmlFor="quick-add" className="sr-only">
        Agregar actividad rápida
      </Label>
      <Input id="quick-add" placeholder="Agregar actividad rápida… (Enter)" value={title} onChange={(e) => setTitle(e.target.value)} maxLength={300} className="flex-1" />
      <Input aria-label="Vence (opcional)" type="datetime-local" value={due} onChange={(e) => setDue(e.target.value)} className="sm:w-56" />
      <Button type="submit" variant="secondary" disabled={!title.trim() || quick.isPending}>
        {quick.isPending ? <Loader2 className="animate-spin" aria-hidden /> : <Plus aria-hidden />}
        Agregar
      </Button>
    </form>
  )
}

function FiltersBar({ value, onChange }: { value: Filters; onChange: (f: Filters) => void }) {
  const tags = useTags()
  const processes = useProcesses()
  const set = (patch: Partial<Filters>) => onChange({ ...value, ...patch })
  const active = Object.values(value).some(Boolean)
  return (
    <div className="grid gap-2 sm:grid-cols-2 lg:grid-cols-[repeat(5,minmax(0,1fr))_auto]">
      <NativeSelect aria-label="Estado" value={value.status} onChange={(e) => set({ status: e.target.value as TodoStatus | "" })}>
        <option value="">Todos los estados</option>
        {(Object.keys(STATUS_META) as TodoStatus[]).map((s) => (
          <option key={s} value={s}>
            {STATUS_META[s].label}
          </option>
        ))}
      </NativeSelect>
      <Input aria-label="Vence desde" type="date" value={value.dueFrom} onChange={(e) => set({ dueFrom: e.target.value })} />
      <Input aria-label="Vence hasta" type="date" value={value.dueTo} onChange={(e) => set({ dueTo: e.target.value })} />
      <NativeSelect aria-label="Etiqueta" value={value.tagId} onChange={(e) => set({ tagId: e.target.value })}>
        <option value="">Todas las etiquetas</option>
        {(tags.data ?? []).map((t) => (
          <option key={t.id} value={t.id}>
            {t.name}
          </option>
        ))}
      </NativeSelect>
      <NativeSelect aria-label="Proceso" value={value.processId} onChange={(e) => set({ processId: e.target.value })}>
        <option value="">Todos los procesos</option>
        {(processes.data ?? []).map((p) => (
          <option key={p.id} value={p.id}>
            {p.title}
          </option>
        ))}
      </NativeSelect>
      <Button variant="ghost" size="sm" className="h-9" disabled={!active} onClick={() => onChange(EMPTY_FILTERS)}>
        Limpiar
      </Button>
    </div>
  )
}

function MyTodos() {
  const [filters, setFilters] = React.useState<Filters>(EMPTY_FILTERS)
  const actions = useTodoActions()
  const query = useInfiniteQuery({
    queryKey: [...qk.todos, "list", filters],
    initialPageParam: undefined as string | undefined,
    queryFn: ({ pageParam }) =>
      unwrap(
        api.GET("/api/todos", {
          params: {
            query: {
              status: filters.status || undefined,
              dueFrom: dayBoundary(filters.dueFrom, false),
              dueTo: dayBoundary(filters.dueTo, true),
              tagId: filters.tagId || undefined,
              processId: filters.processId || undefined,
              limit: 50,
              cursor: pageParam,
            },
          },
        }),
      ),
    getNextPageParam: (last) => last.nextCursor ?? undefined,
  })
  const items = query.data?.pages.flatMap((p) => p.items) ?? []
  const filtered = Object.values(filters).some(Boolean)

  return (
    <>
      <PushToggle />
      <QuickAdd />
      <FiltersBar value={filters} onChange={setFilters} />
      {query.isPending ? (
        <LoadingRows />
      ) : query.error && !query.data ? (
        <ErrorPanel error={query.error} onRetry={() => void query.refetch()} />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<ListTodo className="h-5 w-5" />}
          title={filtered ? "Nada coincide con los filtros" : "Sin actividades pendientes"}
          description={filtered ? "Prueba con otros filtros o límpialos." : "Crea una actividad o programa una recurrente."}
        />
      ) : (
        <ul className="space-y-2" aria-label="Actividades">
          {items.map((t) => (
            <TodoRow
              key={t.id}
              todo={t}
              canEdit={t.canEdit}
              onEdit={actions.onEdit}
              onDelete={actions.onDelete}
              onTransition={actions.onTransition}
            />
          ))}
        </ul>
      )}
      {query.hasNextPage && (
        <div className="flex justify-center">
          <Button variant="outline" size="sm" onClick={() => void query.fetchNextPage()} disabled={query.isFetchingNextPage}>
            {query.isFetchingNextPage && <Loader2 className="animate-spin" aria-hidden />}
            Cargar más
          </Button>
        </div>
      )}
      {actions.dialogs}
    </>
  )
}

function TeamTodos() {
  const me = useSession()
  const isAdmin = me?.role === "ADMIN"
  // ADMIN puede ver el equipo de cualquiera; el resto, solo a quienes dependen de él.
  const users = useUsers(isAdmin)
  const subordinates = useQuery({
    queryKey: ["org-nodes", "subordinates"],
    queryFn: () => unwrap(api.GET("/api/org-nodes/subordinates")).then((r) => r.items),
    enabled: !isAdmin,
  })
  const people = isAdmin
    ? (users.data ?? []).filter((u) => u.role !== "CLIENT" && !u.isService && u.id !== me?.id).map((u) => ({ id: u.id, name: u.name }))
    : (subordinates.data ?? []).map((s) => ({ id: s.userId, name: s.name }))
  const [rootUserId, setRootUserId] = React.useState("")
  const [status, setStatus] = React.useState<TodoStatus | "">("")
  const actions = useTodoActions()
  const query = useQuery({
    queryKey: [...qk.todos, "team", { rootUserId, status }],
    queryFn: () =>
      unwrap(api.GET("/api/todos/team", { params: { query: { rootUserId: rootUserId || undefined, status: status || undefined } } })),
  })

  return (
    <div className="space-y-4">
      <div className="flex flex-col gap-2 sm:flex-row sm:items-end">
        <div className="space-y-1.5 sm:w-72">
          <Label htmlFor="team-root">Equipo de</Label>
          <NativeSelect id="team-root" value={rootUserId} onChange={(e) => setRootUserId(e.target.value)}>
            <option value="">Yo (mi línea en el organigrama)</option>
            {people.map((u) => (
              <option key={u.id} value={u.id}>
                {u.name}
              </option>
            ))}
          </NativeSelect>
        </div>
        <NativeSelect aria-label="Estado" className="sm:w-48" value={status} onChange={(e) => setStatus(e.target.value as TodoStatus | "")}>
          <option value="">Todos los estados</option>
          {(Object.keys(STATUS_META) as TodoStatus[]).map((s) => (
            <option key={s} value={s}>
              {STATUS_META[s].label}
            </option>
          ))}
        </NativeSelect>
      </div>
      {!isAdmin && (
        <p className="text-xs text-fg-subtle">Solo puedes ver a las personas que dependen de ti en el organigrama.</p>
      )}
      {query.isPending ? (
        <LoadingRows />
      ) : query.error ? (
        <ErrorPanel error={query.error} onRetry={() => void query.refetch()} />
      ) : query.data.length === 0 || query.data.every((g) => g.todos.length === 0) ? (
        <EmptyState
          icon={<Users className="h-5 w-5" />}
          title="Sin actividades en el equipo"
          description="Las actividades de las personas a tu cargo (según el organigrama) aparecerán aquí."
        />
      ) : (
        <div className="space-y-6">
          {query.data.map((g) => (
            <section key={g.userId} aria-label={g.userName} className="space-y-2">
              <h3 className="flex items-baseline gap-2 text-sm font-semibold">
                {g.userName}
                <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">{g.todos.length} actividades</span>
              </h3>
              {g.todos.length === 0 ? (
                <p className="text-xs text-fg-subtle">Sin actividades.</p>
              ) : (
                <ul className="space-y-2">
                  {g.todos.map((t) => (
                    <TodoRow
                      key={t.id}
                      todo={t}
                      canEdit={t.canEdit}
                      onEdit={actions.onEdit}
                      onDelete={actions.onDelete}
                      onTransition={actions.onTransition}
                    />
                  ))}
                </ul>
              )}
            </section>
          ))}
        </div>
      )}
      {actions.dialogs}
    </div>
  )
}
