import * as React from "react"
import { Eye, RotateCcw } from "lucide-react"
import { type FlowDiff, useFlowActions, useFlowDiff, useFlowVersion, useFlowVersions } from "@/api/flows"
import { ConfirmDialog, EmptyLine, ErrorBlock, fmtDate, LoadingBlock, Section } from "@/components/work/common"
import { DiffViewer } from "@/components/versions/diff-viewer"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { cn } from "@/lib/utils"
import { fromServerGraph } from "./flow-model"
import { LazyFlowEditor } from "./lazy"

const asObj = (v: unknown): Record<string, unknown> => (v && typeof v === "object" ? (v as Record<string, unknown>) : { valor: v })
const text = (x: unknown) => (typeof x === "string" ? x : "")
const describe = (v: unknown) => {
  const o = asObj(v)
  const data = asObj(o.data)
  return [text(o.type), text(data.label) || text(o.label) || text(o.id)].filter(Boolean).join(" · ") || "?"
}

/** Versiones de un flow: lista, ver una versión (lienzo de solo lectura), diff y restaurar. */
export function FlowVersions({ flowId, canEdit }: { flowId: string; canEdit: boolean }) {
  const versions = useFlowVersions(flowId)
  const { restore } = useFlowActions(flowId)
  const [from, setFrom] = React.useState<number | null>(null)
  const [to, setTo] = React.useState<number | null>(null)
  const [viewing, setViewing] = React.useState<number | null>(null)
  const [restoring, setRestoring] = React.useState<number | null>(null)
  const [note, setNote] = React.useState("")
  const items = React.useMemo(() => (versions.data ?? []).toSorted((a, b) => b.version - a.version), [versions.data])
  const effFrom = from ?? items[1]?.version ?? null
  const effTo = to ?? items[0]?.version ?? null
  const diff = useFlowDiff(flowId, effFrom, effTo)

  if (versions.isPending) return <LoadingBlock label="Cargando versiones" />
  if (versions.isError) return <ErrorBlock error={versions.error} onRetry={() => void versions.refetch()} />
  if (items.length === 0) return <EmptyLine>Sin versiones.</EmptyLine>

  return (
    <div className="grid gap-6 lg:grid-cols-[minmax(0,320px)_1fr]">
      <Section title="Versiones">
        <ol className="space-y-1.5">
          {items.map((v) => (
            <li key={v.version} className={cn("rounded-md border border-border bg-elevated px-3 py-2", viewing === v.version && "border-accent-border bg-accent-subtle")}>
              <div className="flex items-center gap-2">
                <span className="font-mono text-xs font-medium">v{v.version}</span>
                {v.current && <Badge variant="accent">actual</Badge>}
                <span className="ml-auto font-mono text-[10px] text-fg-subtle">{fmtDate(v.createdAt)}</span>
              </div>
              <p className="text-xs text-fg-muted">{v.name}</p>
              {v.note && <p className="mt-1 text-xs">{v.note}</p>}
              <div className="mt-2 flex flex-wrap items-center gap-1">
                <label className="inline-flex items-center gap-1 text-[11px] text-fg-muted">
                  <input type="radio" name="fv-from" checked={effFrom === v.version} onChange={() => setFrom(v.version)} aria-label={`Comparar desde v${v.version}`} />
                  desde
                </label>
                <label className="ml-2 inline-flex items-center gap-1 text-[11px] text-fg-muted">
                  <input type="radio" name="fv-to" checked={effTo === v.version} onChange={() => setTo(v.version)} aria-label={`Comparar hasta v${v.version}`} />
                  hasta
                </label>
                <Button variant="ghost" size="sm" className="ml-auto h-7 text-xs" onClick={() => setViewing(v.version)} aria-label={`Ver v${v.version}`}>
                  <Eye className="h-3 w-3" aria-hidden />
                  Ver
                </Button>
                {canEdit && !v.current && (
                  <Button variant="ghost" size="sm" className="h-7 text-xs" onClick={() => setRestoring(v.version)} aria-label={`Restaurar v${v.version}`}>
                    <RotateCcw className="h-3 w-3" aria-hidden />
                    Restaurar
                  </Button>
                )}
              </div>
            </li>
          ))}
        </ol>
      </Section>

      <div className="min-w-0">
        {viewing !== null ? (
          <VersionCanvas flowId={flowId} version={viewing} onClose={() => setViewing(null)} />
        ) : (
          <Section title={effFrom !== null && effTo !== null ? `Cambios de v${effFrom} a v${effTo}` : "Comparar"}>
            {effFrom === null || effTo === null ? (
              <EmptyLine>Solo hay una versión.</EmptyLine>
            ) : effFrom === effTo ? (
              <EmptyLine>Elige dos versiones distintas.</EmptyLine>
            ) : diff.isPending ? (
              <LoadingBlock />
            ) : diff.isError ? (
              <ErrorBlock error={diff.error} />
            ) : (
              <FlowDiffView diff={diff.data} />
            )}
          </Section>
        )}
      </div>

      <ConfirmDialog
        open={restoring !== null}
        onOpenChange={(o) => !o && setRestoring(null)}
        title={`¿Restaurar la versión ${restoring}?`}
        description="Se crea una versión nueva con esa definición; la actual queda en el historial. Las cabeceras secretas se conservan cifradas."
        confirmLabel="Restaurar"
        pending={restore.isPending}
        onConfirm={() =>
          restoring !== null &&
          restore.mutate(
            { version: restoring, note: note.trim() || undefined },
            {
              onSuccess: () => {
                setRestoring(null)
                setNote("")
                setFrom(null)
                setTo(null)
              },
            },
          )
        }
      >
        <div className="space-y-1.5">
          <Label htmlFor="fv-note">Nota (opcional)</Label>
          <Input id="fv-note" value={note} onChange={(e) => setNote(e.target.value)} maxLength={500} />
        </div>
      </ConfirmDialog>
    </div>
  )
}

export function FlowDiffView({ diff }: { diff: FlowDiff }) {
  const empty =
    !diff.nameChanged &&
    !diff.triggersChanged &&
    [diff.nodes, diff.edges].every((c) => c.added.length === 0 && c.removed.length === 0 && c.changed.length === 0)
  if (empty) return <EmptyLine>No hay diferencias entre estas versiones.</EmptyLine>
  return (
    <div className="space-y-6">
      {(diff.nameChanged || diff.triggersChanged) && (
        <ul className="space-y-1 text-sm">
          {diff.nameChanged && <li>Cambió el nombre del flujo.</li>}
          {diff.triggersChanged && <li>Cambiaron los disparadores.</li>}
        </ul>
      )}
      {(["nodes", "edges"] as const).map((k) => {
        const c = diff[k]
        if (!c.added.length && !c.removed.length && !c.changed.length) return null
        return (
          <section key={k} className="space-y-2" aria-label={k === "nodes" ? "Nodos" : "Conexiones"}>
            <h3 className="text-sm font-medium">{k === "nodes" ? "Nodos" : "Conexiones"}</h3>
            <ul className="space-y-1 text-sm">
              {c.added.map((a, i) => (
                <li key={`a${i}`} className="text-success">
                  + {describe(a)}
                </li>
              ))}
              {c.removed.map((r, i) => (
                <li key={`r${i}`} className="text-danger">
                  − {describe(r)}
                </li>
              ))}
            </ul>
            {c.changed.map((ch) => (
              <div key={ch.id} className="space-y-1 rounded-md border border-border p-2">
                <p className="font-mono text-[11px] text-fg-muted">~ {describe(ch.after)}</p>
                <DiffViewer before={asObj(ch.before)} after={asObj(ch.after)} />
              </div>
            ))}
          </section>
        )
      })}
    </div>
  )
}

function VersionCanvas({ flowId, version, onClose }: { flowId: string; version: number; onClose: () => void }) {
  const v = useFlowVersion(flowId, version)
  return (
    <Section
      title={`Versión ${version}`}
      actions={
        <Button variant="ghost" size="sm" onClick={onClose}>
          Volver a comparar
        </Button>
      }
    >
      {v.isPending ? (
        <LoadingBlock />
      ) : v.isError ? (
        <ErrorBlock error={v.error} />
      ) : (
        <LazyFlowEditor key={version} initialName={v.data.name} initial={fromServerGraph(v.data)} canEdit={false} />
      )}
    </Section>
  )
}
