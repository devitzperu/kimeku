import * as React from "react"
import { Eye, GitCompare, RotateCcw } from "lucide-react"
import { useProcessDiff, useProcessVersion, useProcessVersions, useRestoreProcessVersion } from "@/api/processes"
import { MarkdownView } from "@/components/shared/markdown-view"
import { ConfirmDialog, EmptyLine, ErrorBlock, fmtDate, LoadingBlock, Section } from "@/components/work/common"
import { DiffViewer } from "@/components/versions/diff-viewer"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"
import { StepsView } from "./steps"

export const PROCESS_FIELD_LABELS: Record<string, string> = {
  title: "Título",
  description: "Descripción",
  steps: "Pasos",
  parentId: "Proceso padre",
  position: "Orden",
  areaIds: "Áreas",
  clientIds: "Clientes",
  tagIds: "Etiquetas",
  codeBlocks: "Bloques de código",
  attachmentFileIds: "Adjuntos",
  order: "Orden",
}

/** Versiones de un proceso: lista, vista de una versión, diff entre dos y restaurar. */
export function ProcessVersions({ processId, canEdit }: { processId: string; canEdit: boolean }) {
  const versions = useProcessVersions(processId)
  const [from, setFrom] = React.useState<number | null>(null)
  const [to, setTo] = React.useState<number | null>(null)
  const [viewing, setViewing] = React.useState<number | null>(null)
  const [restoring, setRestoring] = React.useState<number | null>(null)
  const restore = useRestoreProcessVersion(processId)
  const current = versions.data?.currentVersion
  // Por defecto: comparar la penúltima con la última.
  const sortedNums = (versions.data?.items ?? []).map((v) => v.version).toSorted((a, b) => b - a)
  const effFrom = from ?? sortedNums[1] ?? null
  const effTo = to ?? sortedNums[0] ?? null


  if (versions.isPending) return <LoadingBlock label="Cargando versiones" />
  if (versions.isError) return <ErrorBlock error={versions.error} onRetry={() => void versions.refetch()} />
  const items = versions.data.items.toSorted((a, b) => b.version - a.version)
  if (items.length === 0) return <EmptyLine>Todavía no hay versiones guardadas.</EmptyLine>

  return (
    <div className="grid gap-6 lg:grid-cols-[minmax(0,340px)_1fr]">
      <Section title={`Versiones · actual v${current}`}>
        <ol className="space-y-1.5" aria-label="Lista de versiones">
          {items.map((v) => (
            <li
              key={v.version}
              className={cn("rounded-md border border-border bg-elevated px-3 py-2", viewing === v.version && "border-accent-border bg-accent-subtle")}
            >
              <div className="flex items-center gap-2">
                <span className="font-mono text-xs font-medium">v{v.version}</span>
                {v.version === current && <Badge variant="accent">actual</Badge>}
                <span className="ml-auto font-mono text-[10px] text-fg-subtle">{fmtDate(v.createdAt)}</span>
              </div>
              <p className="mt-0.5 text-xs text-fg-muted">{v.editedByName ?? "—"}</p>
              {v.note && <p className="mt-1 text-xs">{v.note}</p>}
              <div className="mt-2 flex flex-wrap items-center gap-1">
                <label className="inline-flex items-center gap-1 text-[11px] text-fg-muted">
                  <input type="radio" name="ver-from" checked={effFrom === v.version} onChange={() => setFrom(v.version)} aria-label={`Comparar desde v${v.version}`} />
                  desde
                </label>
                <label className="ml-2 inline-flex items-center gap-1 text-[11px] text-fg-muted">
                  <input type="radio" name="ver-to" checked={effTo === v.version} onChange={() => setTo(v.version)} aria-label={`Comparar hasta v${v.version}`} />
                  hasta
                </label>
                <Button variant="ghost" size="sm" className="ml-auto h-7 text-xs" onClick={() => setViewing(v.version)} aria-label={`Ver v${v.version}`}>
                  <Eye className="h-3 w-3" aria-hidden />
                  Ver
                </Button>
                {canEdit && v.version !== current && (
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

      <div className="min-w-0 space-y-6">
        {viewing !== null ? (
          <VersionSnapshot processId={processId} version={viewing} onClose={() => setViewing(null)} />
        ) : (
          <VersionDiff processId={processId} from={effFrom} to={effTo} />
        )}
      </div>

      <ConfirmDialog
        open={restoring !== null}
        onOpenChange={(o) => !o && setRestoring(null)}
        title={`¿Restaurar la versión ${restoring}?`}
        description="Se crea una versión nueva con el contenido de esa versión. Nada se pierde: la versión actual queda en el historial."
        confirmLabel="Restaurar"
        pending={restore.isPending}
        onConfirm={() =>
          restoring !== null &&
          restore.mutate(restoring, {
            onSuccess: () => {
              setRestoring(null)
              setFrom(null)
              setTo(null)
              void versions.refetch()
            },
          })
        }
      />
    </div>
  )
}

function VersionDiff({ processId, from, to }: { processId: string; from: number | null; to: number | null }) {
  const diff = useProcessDiff(processId, from, to)
  const { before, after } = React.useMemo(() => {
    const b: Record<string, unknown> = {}
    const a: Record<string, unknown> = {}
    for (const c of diff.data?.changes ?? []) {
      b[c.field] = c.old
      a[c.field] = c.new
    }
    return { before: b, after: a }
  }, [diff.data])

  return (
    <Section
      title={from !== null && to !== null ? `Cambios de v${from} a v${to}` : "Comparar versiones"}
      actions={<GitCompare className="h-3.5 w-3.5 text-fg-subtle" aria-hidden />}
    >
      {from === null || to === null ? (
        <EmptyLine>Elige «desde» y «hasta» en la lista para comparar.</EmptyLine>
      ) : from === to ? (
        <EmptyLine>Elige dos versiones distintas.</EmptyLine>
      ) : diff.isPending ? (
        <LoadingBlock label="Calculando diferencias" />
      ) : diff.isError ? (
        <ErrorBlock error={diff.error} onRetry={() => void diff.refetch()} />
      ) : (
        <DiffViewer before={before} after={after} labels={PROCESS_FIELD_LABELS} textFields={["description"]} />
      )}
    </Section>
  )
}

function VersionSnapshot({ processId, version, onClose }: { processId: string; version: number; onClose: () => void }) {
  const v = useProcessVersion(processId, version)
  return (
    <Section
      title={`Contenido de la versión ${version}`}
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
        <article className="space-y-4 rounded-lg border border-border bg-elevated p-4">
          <h3 className="text-lg font-semibold">{v.data.data.title ?? "(sin título)"}</h3>
          <p className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
            {fmtDate(v.data.createdAt)} {v.data.note ? `· ${v.data.note}` : ""}
          </p>
          <MarkdownView source={v.data.data.description} />
          <StepsView steps={v.data.data.steps ?? []} />
        </article>
      )}
    </Section>
  )
}
