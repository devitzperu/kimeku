/**
 * Repositorio vinculado a un proceso (GitHub/GitLab): ver estado de los bloques de código
 * (con los desactualizados respecto al remoto), sincronizar, hacer commit de un bloque y
 * activar el webhook.
 */
import * as React from "react"
import { useMutation, useQueryClient } from "@tanstack/react-query"
import { AlertTriangle, CheckCircle2, GitBranch, GitCommit, Link2Off, Loader2, RefreshCw, Webhook } from "lucide-react"
import { api, ApiError, type Schemas, unwrap } from "@/api/client"
import { type ProcessDetail, processKeys, useRepoBinding } from "@/api/processes"
import { ConfirmDialog, EmptyLine, ErrorBlock, LoadingBlock, Section } from "@/components/work/common"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Dialog, DialogContent, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"

type BindingInput = Schemas["RepoBindingInput"]

export function RepoBindingPanel({ process, canEdit }: { process: ProcessDetail; canEdit: boolean }) {
  const id = process.id
  const qc = useQueryClient()
  const [remote, setRemote] = React.useState(false)
  const binding = useRepoBinding(id, remote)
  const [commitBlock, setCommitBlock] = React.useState<string | null>(null)
  const [message, setMessage] = React.useState("")
  const [unlinking, setUnlinking] = React.useState(false)
  const [webhookUrl, setWebhookUrl] = React.useState<string | null>(null)

  const refresh = () => {
    void qc.invalidateQueries({ queryKey: ["processes", "binding", id] })
    void qc.invalidateQueries({ queryKey: processKeys.detail(id) })
  }

  const save = useMutation({
    mutationFn: (body: BindingInput) => unwrap(api.PUT("/api/processes/{id}/repo-binding", { params: { path: { id } }, body })),
    meta: { successMessage: "Repositorio vinculado" },
    onSuccess: refresh,
  })
  const unlink = useMutation({
    mutationFn: () => unwrap(api.DELETE("/api/processes/{id}/repo-binding", { params: { path: { id } } })),
    meta: { successMessage: "Repositorio desvinculado" },
    onSuccess: () => {
      setUnlinking(false)
      refresh()
    },
  })
  const sync = useMutation({
    mutationFn: () => unwrap(api.POST("/api/processes/{id}/repo-binding/sync", { params: { path: { id } } })),
    onSuccess: refresh,
  })
  const commit = useMutation({
    mutationFn: (body: { codeBlockId: string; message: string }) => unwrap(api.POST("/api/processes/{id}/repo-binding/commit", { params: { path: { id } }, body })),
    meta: { successMessage: "Commit creado" },
    onSuccess: () => {
      setCommitBlock(null)
      setMessage("")
      refresh()
    },
  })
  const webhook = useMutation({
    mutationFn: () => unwrap(api.POST("/api/processes/{id}/repo-binding/webhook", { params: { path: { id } } })),
    onSuccess: (w) => {
      setWebhookUrl(w.callbackUrl)
      refresh()
    },
  })

  if (binding.isPending) return <LoadingBlock label="Cargando repositorio" />
  if (binding.isError) {
    if (binding.error instanceof ApiError && binding.error.status === 404) {
      return canEdit ? (
        <BindForm onSubmit={(b) => save.mutate(b)} pending={save.isPending} />
      ) : (
        <EmptyLine>Este proceso no tiene un repositorio vinculado.</EmptyLine>
      )
    }
    return <ErrorBlock error={binding.error} onRetry={() => void binding.refetch()} />
  }

  const b = binding.data
  const blocksById = new Map(process.codeBlocks.map((c) => [c.id, c]))
  const stale = b.codeBlocks.filter((c) => c.stale)

  return (
    <div className="space-y-6">
      <div className="flex flex-wrap items-center gap-3 rounded-lg border border-border bg-elevated p-4">
        <GitBranch className="h-4 w-4 text-fg-muted" aria-hidden />
        <div className="min-w-0">
          <p className="text-sm font-medium">
            {b.provider === "github" ? "GitHub" : "GitLab"} · {b.repoFullName}
          </p>
          <p className="font-mono text-[11px] text-fg-subtle">
            rama {b.defaultBranch} · carpeta {b.basePath || "/"}
            {b.baseUrl ? ` · ${b.baseUrl}` : ""}
          </p>
        </div>
        <Badge variant={b.webhookActive ? "success" : "outline"}>{b.webhookActive ? "webhook activo" : "sin webhook"}</Badge>
        <div className="ml-auto flex flex-wrap gap-2">
          <Button variant="outline" size="sm" onClick={() => (remote ? void binding.refetch() : setRemote(true))} disabled={binding.isFetching}>
            {binding.isFetching ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <RefreshCw className="h-3.5 w-3.5" aria-hidden />}
            Comprobar remoto
          </Button>
          {canEdit && (
            <>
              <Button variant="outline" size="sm" onClick={() => sync.mutate()} disabled={sync.isPending}>
                {sync.isPending && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
                Traer cambios del repositorio
              </Button>
              {!b.webhookActive && (
                <Button variant="outline" size="sm" onClick={() => webhook.mutate()} disabled={webhook.isPending}>
                  <Webhook className="h-3.5 w-3.5" aria-hidden />
                  Activar webhook
                </Button>
              )}
              <Button variant="ghost" size="sm" className="text-danger" onClick={() => setUnlinking(true)}>
                <Link2Off className="h-3.5 w-3.5" aria-hidden />
                Desvincular
              </Button>
            </>
          )}
        </div>
      </div>

      {webhookUrl && <p className="rounded-md border border-success/30 bg-success-subtle px-3 py-2 text-xs text-success">Webhook creado: {webhookUrl}</p>}

      {sync.data && (
        <output className="block rounded-md border border-border bg-elevated p-3 text-sm">
          <p>{sync.data.changed ? `Se actualizó el proceso (versión ${sync.data.version}).` : "Sin cambios en el repositorio."}</p>
          <ul className="mt-1 space-y-0.5 text-xs text-fg-muted">
            {sync.data.blocks.map((s) => (
              <li key={s.codeBlockId}>
                {s.path ?? s.codeBlockId}: {s.status}
                {s.error ? ` — ${s.error}` : ""}
              </li>
            ))}
          </ul>
        </output>
      )}

      {remote && stale.length > 0 && (
        <output className="flex items-center gap-2 rounded-md border border-warning/40 bg-warning-subtle px-3 py-2 text-xs text-warning">
          <AlertTriangle className="h-3.5 w-3.5" aria-hidden />
          {stale.length === 1 ? "Un bloque difiere del repositorio" : `${stale.length} bloques difieren del repositorio`}: la documentación puede estar desactualizada.
        </output>
      )}

      <Section title="Bloques de código vinculados">
        {b.codeBlocks.length === 0 ? (
          <EmptyLine>Ningún bloque de código tiene ruta. Añade una ruta a un bloque en la edición del proceso.</EmptyLine>
        ) : (
          <ul className="space-y-2">
            {b.codeBlocks.map((c) => {
              const block = blocksById.get(c.id)
              return (
                <li key={c.id} className="flex flex-wrap items-center gap-2 rounded-md border border-border bg-elevated px-3 py-2 text-sm" data-stale={c.stale ? "true" : undefined}>
                  <span className="font-mono text-xs">{c.path ?? block?.path ?? c.id}</span>
                  {block && <Badge variant="outline">{block.language}</Badge>}
                  {c.error ? (
                    <Badge variant="danger" title={c.error}>
                      error
                    </Badge>
                  ) : c.stale === true ? (
                    <Badge variant="warning">desactualizado</Badge>
                  ) : c.stale === false ? (
                    <Badge variant="success">
                      <CheckCircle2 className="mr-1 h-3 w-3" aria-hidden />
                      al día
                    </Badge>
                  ) : null}
                  <span className="ml-auto font-mono text-[10px] text-fg-subtle">
                    {c.lastCommitSha ? `commit ${c.lastCommitSha.slice(0, 7)}` : "sin commit"}
                    {c.remoteSha && c.remoteSha !== c.lastSha ? ` · remoto ${c.remoteSha.slice(0, 7)}` : ""}
                  </span>
                  {canEdit && (
                    <Button variant="ghost" size="sm" className="h-7 text-xs" onClick={() => setCommitBlock(c.id)}>
                      <GitCommit className="h-3 w-3" aria-hidden />
                      Commit
                    </Button>
                  )}
                </li>
              )
            })}
          </ul>
        )}
      </Section>

      <Dialog open={commitBlock !== null} onOpenChange={(o) => !o && setCommitBlock(null)}>
        <DialogContent>
          <form
            className="space-y-4"
            onSubmit={(e) => {
              e.preventDefault()
              if (commitBlock && message.trim()) commit.mutate({ codeBlockId: commitBlock, message: message.trim() })
            }}
          >
            <DialogHeader>
              <DialogTitle>Commit del bloque al repositorio</DialogTitle>
            </DialogHeader>
            <div className="space-y-1.5">
              <Label htmlFor="commit-msg">Mensaje</Label>
              <Input id="commit-msg" value={message} onChange={(e) => setMessage(e.target.value)} autoFocus maxLength={500} />
            </div>
            <DialogFooter>
              <Button type="button" variant="outline" onClick={() => setCommitBlock(null)}>
                Cancelar
              </Button>
              <Button type="submit" disabled={!message.trim() || commit.isPending}>
                {commit.isPending && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
                Hacer commit
              </Button>
            </DialogFooter>
          </form>
        </DialogContent>
      </Dialog>

      <ConfirmDialog
        open={unlinking}
        onOpenChange={setUnlinking}
        title="¿Desvincular el repositorio?"
        description="Los bloques de código se conservan en el proceso; solo se deja de seguir el repositorio."
        confirmLabel="Desvincular"
        destructive
        pending={unlink.isPending}
        onConfirm={() => unlink.mutate()}
      />
    </div>
  )
}

function BindForm({ onSubmit, pending }: { onSubmit: (b: BindingInput) => void; pending: boolean }) {
  const [provider, setProvider] = React.useState<"github" | "gitlab">("github")
  const [repo, setRepo] = React.useState("")
  const [branch, setBranch] = React.useState("")
  const [basePath, setBasePath] = React.useState("")
  const [baseUrl, setBaseUrl] = React.useState("")
  return (
    <form
      className="space-y-4 rounded-lg border border-border bg-elevated p-4"
      onSubmit={(e) => {
        e.preventDefault()
        if (!repo.trim()) return
        onSubmit({
          provider,
          repoFullName: repo.trim(),
          defaultBranch: branch.trim() || null,
          basePath: basePath.trim() || null,
          baseUrl: provider === "gitlab" && baseUrl.trim() ? baseUrl.trim() : null,
        })
      }}
      aria-label="Vincular repositorio"
    >
      <p className="text-sm text-fg-muted">
        Vincula un repositorio para comparar los bloques de código del proceso con lo que realmente se ejecuta. Requiere la integración configurada por
        un administrador.
      </p>
      <div className="grid gap-3 sm:grid-cols-2">
        <div className="space-y-1.5">
          <Label htmlFor="rb-provider">Proveedor</Label>
          <Select value={provider} onValueChange={(v) => setProvider(v as "github" | "gitlab")}>
            <SelectTrigger id="rb-provider">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="github">GitHub</SelectItem>
              <SelectItem value="gitlab">GitLab</SelectItem>
            </SelectContent>
          </Select>
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="rb-repo">Repositorio (owner/nombre)</Label>
          <Input id="rb-repo" value={repo} onChange={(e) => setRepo(e.target.value)} placeholder="empresa/operaciones" className="font-mono text-xs" />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="rb-branch">Rama (opcional)</Label>
          <Input id="rb-branch" value={branch} onChange={(e) => setBranch(e.target.value)} placeholder="main" className="font-mono text-xs" />
        </div>
        <div className="space-y-1.5">
          <Label htmlFor="rb-path">Carpeta base (opcional)</Label>
          <Input id="rb-path" value={basePath} onChange={(e) => setBasePath(e.target.value)} placeholder="procesos/cierre" className="font-mono text-xs" />
        </div>
        {provider === "gitlab" && (
          <div className="space-y-1.5 sm:col-span-2">
            <Label htmlFor="rb-url">URL de GitLab (autoalojado, opcional)</Label>
            <Input id="rb-url" value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} placeholder="URL base de tu GitLab" />
          </div>
        )}
      </div>
      <div className="flex justify-end">
        <Button type="submit" disabled={!repo.trim() || pending}>
          {pending && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
          Vincular
        </Button>
      </div>
    </form>
  )
}
