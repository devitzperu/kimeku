import * as React from "react"
import { Link, useNavigate, useParams, useSearch } from "@tanstack/react-router"
import { ChevronRight, FileText, Pencil, Play, Plus, Trash2, Workflow } from "lucide-react"
import { useFlowList } from "@/api/flows"
import { useRole, useUsers } from "@/api/lookups"
import { useDeleteProcess, useProcess, useProcessActivity } from "@/api/processes"
import { ActivityTimeline } from "@/components/activity/activity-timeline"
import { CodeBlocksView } from "@/components/processes/code-blocks"
import { NewProcessDialog } from "@/components/processes/new-process-dialog"
import { ProcessForm } from "@/components/processes/process-form"
import { PROCESS_FIELD_LABELS, ProcessVersions } from "@/components/processes/process-versions"
import { RepoBindingPanel } from "@/components/processes/repo-binding"
import { StepsView } from "@/components/processes/steps"
import { MarkdownView } from "@/components/shared/markdown-view"
import { AttachmentList } from "@/components/work/attachments"
import { BackLink, ConfirmDialog, EmptyLine, ErrorBlock, fmtDate, LoadingBlock, Section } from "@/components/work/common"
import { StartExecutionDialog } from "@/components/work/start-execution-dialog"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Switch } from "@/components/ui/switch"
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs"

const TABS = ["documento", "editar", "versiones", "actividad", "repositorio"] as const
type Tab = (typeof TABS)[number]

export function ProcesoPage() {
  const { id } = useParams({ from: "/_app/procesos/$id" })
  const { tab: rawTab } = useSearch({ from: "/_app/procesos/$id" })
  const navigate = useNavigate({ from: "/procesos/$id" })
  const { canWrite } = useRole()
  const process = useProcess(id)
  const users = useUsers()
  const remove = useDeleteProcess()
  const [deleting, setDeleting] = React.useState(false)
  const [starting, setStarting] = React.useState(false)
  const [newChild, setNewChild] = React.useState(false)

  const p = process.data
  // Capacidades calculadas por el servidor con `can()`.
  const canEdit = Boolean(p?.canEdit)
  const canDelete = Boolean(p?.canDelete)
  let tab: Tab = (TABS as readonly string[]).includes(rawTab ?? "") ? (rawTab as Tab) : "documento"
  if (tab === "editar" && p && !canEdit) tab = "documento"
  const setTab = (t: string) => void navigate({ search: { tab: t === "documento" ? undefined : t }, replace: true })

  if (process.isPending) {
    return (
      <div className="space-y-6">
        <BackLink to="/procesos" label="Procesos" />
        <LoadingBlock rows={8} label="Cargando proceso" />
      </div>
    )
  }
  if (process.isError) {
    return (
      <div className="space-y-6">
        <BackLink to="/procesos" label="Procesos" />
        <ErrorBlock error={process.error} onRetry={() => void process.refetch()} />
      </div>
    )
  }
  const proc = process.data

  return (
    <div className="space-y-6 animate-fade-in">
      <nav aria-label="Ruta del proceso" className="flex flex-wrap items-center gap-1 font-mono text-[11px] uppercase tracking-wider text-fg-subtle">
        <Link to="/procesos" className="hover:text-fg">
          Procesos
        </Link>
        {proc.breadcrumbs
          .filter((b) => b.id !== proc.id)
          .map((b) => (
            <React.Fragment key={b.id}>
              <ChevronRight className="h-3 w-3" aria-hidden />
              <Link to="/procesos/$id" params={{ id: b.id }} className="hover:text-fg normal-case">
                {b.title}
              </Link>
            </React.Fragment>
          ))}
        <ChevronRight className="h-3 w-3" aria-hidden />
        <span aria-current="page" className="normal-case text-fg">
          {proc.title}
        </span>
      </nav>

      <div className="flex flex-col gap-4 border-b border-border pb-6 md:flex-row md:items-end md:justify-between">
        <div className="min-w-0 space-y-2">
          <p className="font-mono text-[10px] uppercase tracking-widest text-fg-subtle">
            ◆ Proceso · v{proc.version} · actualizado {fmtDate(proc.updatedAt)}
          </p>
          <h1 className="text-2xl font-semibold leading-tight tracking-tight md:text-3xl">{proc.title}</h1>
          <div className="flex flex-wrap gap-1.5">
            {proc.areas.map((a) => (
              <Badge key={a.id} variant="outline">
                {a.name}
              </Badge>
            ))}
            {proc.clients.map((c) => (
              <Badge key={c.id} variant="info">
                {c.name}
              </Badge>
            ))}
            {proc.tags.map((t) => (
              <Badge key={t.id} style={{ borderColor: t.color, color: t.color }} variant="outline">
                {t.name}
              </Badge>
            ))}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {canWrite && (
            <Button size="sm" variant="outline" onClick={() => setStarting(true)}>
              <Play className="h-3.5 w-3.5" aria-hidden />
              Iniciar ejecución
            </Button>
          )}
          {canEdit && tab !== "editar" && (
            <Button size="sm" onClick={() => setTab("editar")}>
              <Pencil className="h-3.5 w-3.5" aria-hidden />
              Editar
            </Button>
          )}
          {canDelete && (
            <Button size="icon-sm" variant="ghost" className="text-danger" onClick={() => setDeleting(true)} aria-label="Eliminar proceso">
              <Trash2 className="h-3.5 w-3.5" />
            </Button>
          )}
        </div>
      </div>

      <Tabs value={tab} onValueChange={setTab}>
        <TabsList>
          <TabsTrigger value="documento">Documento</TabsTrigger>
          {canEdit && <TabsTrigger value="editar">Editar</TabsTrigger>}
          <TabsTrigger value="versiones">Versiones</TabsTrigger>
          <TabsTrigger value="actividad">Actividad</TabsTrigger>
          <TabsTrigger value="repositorio">Repositorio</TabsTrigger>
        </TabsList>

        <TabsContent value="documento" className="pt-6">
          <div className="grid gap-8 lg:grid-cols-[1fr_300px]">
            <div className="min-w-0 space-y-8">
              <Section title="Descripción">
                <MarkdownView source={proc.description} />
              </Section>
              <Section title={`Pasos · ${proc.steps.length}`}>
                <StepsView steps={proc.steps} users={users.data ?? []} />
              </Section>
              {proc.codeBlocks.length > 0 && (
                <Section title="Bloques de código">
                  <CodeBlocksView blocks={proc.codeBlocks} />
                </Section>
              )}
            </div>
            <aside className="space-y-8">
              <Section
                title={`Subprocesos · ${proc.children.length}`}
                actions={
                  canEdit && (
                    <Button size="sm" variant="ghost" className="h-7 text-xs" onClick={() => setNewChild(true)}>
                      <Plus className="h-3 w-3" aria-hidden />
                      Añadir
                    </Button>
                  )
                }
              >
                {proc.children.length === 0 ? (
                  <EmptyLine>Sin subprocesos</EmptyLine>
                ) : (
                  <ol className="space-y-1">
                    {proc.children
                      .toSorted((a, b) => a.position - b.position)
                      .map((c, i) => (
                        <li key={c.id}>
                          <Link to="/procesos/$id" params={{ id: c.id }} className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm hover:bg-subtle">
                            <span className="font-mono text-[10px] text-fg-subtle">{i + 1}</span>
                            <FileText className="h-3.5 w-3.5 text-fg-subtle" aria-hidden />
                            <span className="truncate">{c.title}</span>
                          </Link>
                        </li>
                      ))}
                  </ol>
                )}
              </Section>
              <Section title="Adjuntos">
                <AttachmentList items={proc.attachments} />
              </Section>
              <LinkedFlows processId={proc.id} canWrite={canWrite} />
              <Section title="Trazabilidad">
                <dl className="space-y-1 text-xs text-fg-muted">
                  <div className="flex justify-between gap-2">
                    <dt>Creado</dt>
                    <dd>{fmtDate(proc.createdAt)}</dd>
                  </div>
                  <div className="flex justify-between gap-2">
                    <dt>Última versión</dt>
                    <dd>v{proc.version}</dd>
                  </div>
                </dl>
                <div className="flex flex-wrap gap-2">
                  <Button asChild variant="link" size="sm" className="h-auto p-0 text-xs">
                    <Link to="/bitacora" search={{ processId: proc.id }}>
                      Ver bitácora
                    </Link>
                  </Button>
                  <Button asChild variant="link" size="sm" className="h-auto p-0 text-xs">
                    <Link to="/historial" search={{ processId: proc.id }}>
                      Ver ejecuciones
                    </Link>
                  </Button>
                </div>
              </Section>
            </aside>
          </div>
        </TabsContent>

        {canEdit && (
          <TabsContent value="editar" className="pt-6">
            {tab === "editar" && (
              <ProcessForm
                key={proc.version}
                process={proc}
                onSaved={() => setTab("documento")}
                onCancel={() => setTab("documento")}
                onReload={() => process.refetch()}
              />
            )}
          </TabsContent>
        )}

        <TabsContent value="versiones" className="pt-6">
          {tab === "versiones" && <ProcessVersions processId={proc.id} canEdit={canEdit} />}
        </TabsContent>

        <TabsContent value="actividad" className="pt-6">
          {tab === "actividad" && <ProcessActivity processId={proc.id} />}
        </TabsContent>

        <TabsContent value="repositorio" className="pt-6">
          {tab === "repositorio" && <RepoBindingPanel process={proc} canEdit={canEdit} />}
        </TabsContent>
      </Tabs>

      <ConfirmDialog
        open={deleting}
        onOpenChange={setDeleting}
        title="¿Eliminar este proceso?"
        description="Se eliminan también sus subprocesos. No se puede eliminar si tiene ejecuciones registradas en el historial."
        confirmLabel="Eliminar"
        destructive
        pending={remove.isPending}
        onConfirm={() =>
          remove.mutate(proc.id, {
            onSuccess: () => void navigate({ to: "/procesos", search: {} }),
          })
        }
      />
      <StartExecutionDialog open={starting} onOpenChange={setStarting} processId={proc.id} processTitle={proc.title} />
      <NewProcessDialog open={newChild} onOpenChange={setNewChild} parentId={proc.id} />
    </div>
  )
}

function ProcessActivity({ processId }: { processId: string }) {
  const [includeChildren, setIncludeChildren] = React.useState(true)
  const { timeline } = useProcessActivity(processId, includeChildren)
  return (
    <div className="space-y-4">
      <label className="inline-flex items-center gap-2 text-sm">
        <Switch checked={includeChildren} onCheckedChange={setIncludeChildren} aria-label="Incluir subprocesos" />
        Incluir subprocesos
      </label>
      <ActivityTimeline
        {...timeline}
        showEntity={includeChildren}
        diff={{ labels: PROCESS_FIELD_LABELS, ignore: ["updatedAt", "version"], textFields: ["description"] }}
      />
    </div>
  )
}

function LinkedFlows({ processId, canWrite }: { processId: string; canWrite: boolean }) {
  const flows = useFlowList(processId)
  const items = flows.data?.pages.flatMap((p) => p.items) ?? []
  return (
    <Section
      title="Flujos"
      actions={
        canWrite && (
          <Button asChild size="sm" variant="ghost" className="h-7 text-xs">
            <Link to="/flows/nuevo" search={{ processId }}>
              <Plus className="h-3 w-3" aria-hidden />
              Nuevo
            </Link>
          </Button>
        )
      }
    >
      {flows.isPending ? (
        <LoadingBlock rows={1} />
      ) : items.length === 0 ? (
        <EmptyLine>Sin flujos</EmptyLine>
      ) : (
        <ul className="space-y-1">
          {items.map((f) => (
            <li key={f.id}>
              <Link to="/flows/$id" params={{ id: f.id }} className="flex items-center gap-2 rounded-md px-2 py-1.5 text-sm hover:bg-subtle">
                <Workflow className="h-3.5 w-3.5 text-fg-subtle" aria-hidden />
                <span className="flex-1 truncate">{f.name}</span>
                <Badge variant={f.active ? "success" : "outline"}>{f.active ? "activo" : "inactivo"}</Badge>
              </Link>
            </li>
          ))}
        </ul>
      )}
    </Section>
  )
}
