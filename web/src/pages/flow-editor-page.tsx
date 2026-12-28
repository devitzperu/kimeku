import * as React from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router"
import { AlertTriangle, Play, Trash2, Webhook } from "lucide-react"
import { api, ApiError, type Schemas, unwrap } from "@/api/client"
import { type FlowDetail, flowKeys, useFlow, useFlowActions } from "@/api/flows"
import { useRole, useUsers } from "@/api/lookups"
import { notifyError } from "@/api/query"
import { RunFlowDialog, WebhookDialog } from "@/components/flows/flow-dialogs"
import { FlowExecutions } from "@/components/flows/flow-executions"
import { type FlowGraph, fromServerGraph, toServerGraph } from "@/components/flows/flow-model"
import { FlowVersions } from "@/components/flows/flow-versions"
import { LazyFlowEditor } from "@/components/flows/lazy"
import { PageHeader } from "@/components/layout/page-header"
import { BackLink, ConfirmDialog, ErrorBlock, fmtDate, LoadingBlock } from "@/components/work/common"
import { ProcessPicker } from "@/components/work/process-picker"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Label } from "@/components/ui/label"
import { Switch } from "@/components/ui/switch"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"

/**
 * `nodes`/`edges`/`triggers` en el formato del servidor. El generador de tipos convierte
 * `object[]` sin propiedades en un tipo inutilizable, de ahí la conversión explícita.
 */
const serverBody = (g: FlowGraph) => toServerGraph(g) as unknown as Pick<Schemas["CreateFlow"], "nodes" | "edges" | "triggers">

/** Grafo inicial de un flujo nuevo. */
export const STARTER_FLOW: FlowGraph = {
  nodes: [
    { id: "start_1", type: "start", position: { x: 0, y: 80 }, data: { label: "Inicio", trigger: "manual" } },
    { id: "end_1", type: "end", position: { x: 420, y: 80 }, data: { label: "Fin" } },
  ],
  edges: [{ id: "e_start_1_end_1", source: "start_1", target: "end_1" }],
}

export function FlowNewPage() {
  const { processId: initialProcess } = useSearch({ from: "/_app/flows/nuevo" })
  const navigate = useNavigate()
  const qc = useQueryClient()
  const users = useUsers()
  const [processId, setProcessId] = React.useState<string | null>(initialProcess ?? null)
  const create = useMutation({
    mutationFn: (v: FlowGraph & { name: string }) => {
      if (!processId) throw new ApiError(400, "validation", "Elige el proceso al que pertenece el flujo")
      return unwrap(api.POST("/api/flows", { body: { name: v.name, processId, ...serverBody(v) } }))
    },
    meta: { successMessage: "Flujo creado" },
    onSuccess: (f) => {
      void qc.invalidateQueries({ queryKey: flowKeys.all })
      void navigate({ to: "/flows/$id", params: { id: f.id }, search: {} })
    },
  })

  return (
    <div className="space-y-6 animate-fade-in">
      <BackLink to="/flows" label="Flujos" />
      <PageHeader ribbon="Nuevo flujo" title="Diseña un flujo" description="Arrastra nodos desde la paleta, conéctalos y configura cada uno en el panel lateral." />
      <div className="max-w-md space-y-1.5">
        <Label htmlFor="nf-process">Proceso al que pertenece</Label>
        <ProcessPicker id="nf-process" value={processId} onChange={setProcessId} />
      </div>
      <LazyFlowEditor initialName="Nuevo flujo" initial={STARTER_FLOW} canEdit users={users.data} onSave={(v) => create.mutateAsync(v)} />
    </div>
  )
}

const TABS = ["editor", "versiones", "ejecuciones"] as const

export function FlowEditorPage() {
  const { id } = useParams({ from: "/_app/flows/$id" })
  const { tab: rawTab } = useSearch({ from: "/_app/flows/$id" })
  const navigate = useNavigate({ from: "/flows/$id" })
  const tab = (TABS as readonly string[]).includes(rawTab ?? "") ? rawTab! : "editor"
  const qc = useQueryClient()
  const { canWrite } = useRole()
  const users = useUsers()
  const flow = useFlow(id)
  const actions = useFlowActions(id)
  const [running, setRunning] = React.useState(false)
  const [webhook, setWebhook] = React.useState(false)
  const [deleting, setDeleting] = React.useState(false)
  const [conflict, setConflict] = React.useState(false)

  const save = useMutation({
    mutationFn: ({ graph, version }: { graph: FlowGraph & { name: string }; version: number }) =>
      unwrap(api.PUT("/api/flows/{id}", { params: { path: { id } }, body: { name: graph.name, ...serverBody(graph), expectedVersion: version } })),
    meta: { silentError: true, successMessage: "Flujo guardado" },
    onSuccess: (d) => {
      qc.setQueryData(flowKeys.detail(id), d)
      void qc.invalidateQueries({ queryKey: ["flows", "list"] })
      void qc.invalidateQueries({ queryKey: flowKeys.versions(id) })
    },
    onError: (err) => {
      if (err instanceof ApiError && err.status === 409) setConflict(true)
      else notifyError(err)
    },
  })

  if (flow.isPending)
    return (
      <div className="space-y-6">
        <BackLink to="/flows" label="Flujos" />
        <LoadingBlock rows={6} label="Cargando flujo" />
      </div>
    )
  if (flow.isError)
    return (
      <div className="space-y-6">
        <BackLink to="/flows" label="Flujos" />
        <ErrorBlock error={flow.error} onRetry={() => void flow.refetch()} />
      </div>
    )
  const f: FlowDetail = flow.data

  return (
    <div className="space-y-6 animate-fade-in">
      <BackLink to="/flows" label="Flujos" />
      <PageHeader
        ribbon={`Flujo · v${f.version} · actualizado ${fmtDate(f.updatedAt)}`}
        title={f.name}
        description={
          <>
            Proceso:{" "}
            <Link to="/procesos/$id" params={{ id: f.processId }} className="text-fg hover:text-accent">
              ver proceso
            </Link>
            {f.versionNote ? ` · ${f.versionNote}` : ""}
          </>
        }
        actions={
          <>
            <Badge variant={f.active ? "success" : "outline"}>{f.active ? "activo" : "inactivo"}</Badge>
            {canWrite && (
              <label className="inline-flex items-center gap-2 text-xs text-fg-muted">
                <Switch
                  checked={f.active}
                  onCheckedChange={(on) => actions.activate.mutate(on)}
                  disabled={actions.activate.isPending}
                  aria-label={f.active ? "Desactivar flujo" : "Activar flujo"}
                />
                {f.active ? "Desactivar" : "Activar"}
              </label>
            )}
            <Button size="sm" variant="outline" onClick={() => setWebhook(true)}>
              <Webhook className="h-3.5 w-3.5" aria-hidden />
              Webhook
            </Button>
            {canWrite && (
              <Button size="sm" onClick={() => setRunning(true)}>
                <Play className="h-3.5 w-3.5" aria-hidden />
                Ejecutar
              </Button>
            )}
            {canWrite && (
              <Button size="icon-sm" variant="ghost" className="text-danger" onClick={() => setDeleting(true)} aria-label="Eliminar flujo">
                <Trash2 className="h-3.5 w-3.5" />
              </Button>
            )}
          </>
        }
      />

      <Tabs value={tab} onValueChange={(t) => void navigate({ search: { tab: t === "editor" ? undefined : t }, replace: true })}>
        <TabsList>
          <TabsTrigger value="editor">Editor</TabsTrigger>
          <TabsTrigger value="versiones">Versiones</TabsTrigger>
          <TabsTrigger value="ejecuciones">Ejecuciones</TabsTrigger>
        </TabsList>
        <TabsContent value="editor" className="pt-4">
          {tab === "editor" && (
            <LazyFlowEditor
              // Tras guardar o restaurar se vuelve a montar con la definición del servidor (secretos ocultos incluidos).
              key={f.version}
              initialName={f.name}
              initial={fromServerGraph(f)}
              canEdit={canWrite}
              users={users.data}
              onSave={(graph) => save.mutateAsync({ graph, version: f.version })}
            />
          )}
        </TabsContent>
        <TabsContent value="versiones" className="pt-4">
          {tab === "versiones" && <FlowVersions flowId={id} canEdit={canWrite} />}
        </TabsContent>
        <TabsContent value="ejecuciones" className="pt-4">
          {tab === "ejecuciones" && <FlowExecutions flowId={id} />}
        </TabsContent>
      </Tabs>

      <RunFlowDialog flow={f} open={running} onOpenChange={setRunning} />
      <WebhookDialog flow={f} open={webhook} onOpenChange={setWebhook} canEdit={canWrite} />
      <ConfirmDialog
        open={deleting}
        onOpenChange={setDeleting}
        title="¿Eliminar este flujo?"
        description="Se eliminan su definición, versiones y token de webhook."
        confirmLabel="Eliminar"
        destructive
        pending={actions.remove.isPending}
        onConfirm={() => actions.remove.mutate(undefined, { onSuccess: () => void navigate({ to: "/flows", search: {} }) })}
      />
      <Dialog open={conflict} onOpenChange={setConflict}>
        <DialogContent>
          <DialogHeader>
            <DialogTitle className="flex items-center gap-2">
              <AlertTriangle className="h-4 w-4 text-warning" aria-hidden />
              Otra persona guardó este flujo
            </DialogTitle>
            <DialogDescription>Hay una versión más reciente. Recarga para verla; tus cambios sin guardar se perderán.</DialogDescription>
          </DialogHeader>
          <DialogFooter>
            <Button variant="outline" onClick={() => setConflict(false)}>
              Seguir editando
            </Button>
            <Button
              onClick={async () => {
                await flow.refetch()
                setConflict(false)
              }}
            >
              Recargar
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </div>
  )
}
