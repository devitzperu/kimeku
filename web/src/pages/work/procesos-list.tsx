import * as React from "react"
import { Link, useNavigate, useSearch } from "@tanstack/react-router"
import { FileText, Layers, Plus, Search } from "lucide-react"
import { useRole, useTags } from "@/api/lookups"
import { useProcessList } from "@/api/processes"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { NewProcessDialog } from "@/components/processes/new-process-dialog"
import { ProcessTreePanel } from "@/components/processes/process-tree-panel"
import { ErrorBlock, fromNow, LoadingBlock } from "@/components/work/common"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { SECTIONS } from "@/pages/sections"

export function ProcesosPage() {
  const def = SECTIONS.procesos
  const { q = "" } = useSearch({ from: "/_app/procesos" })
  const navigate = useNavigate({ from: "/procesos" })
  const [text, setText] = React.useState(q)
  const { canWrite } = useRole()
  const list = useProcessList(q)
  const tags = useTags()
  const [dialog, setDialog] = React.useState<{ open: boolean; parentId: string | null }>({ open: false, parentId: null })

  // Búsqueda con espera corta: se refleja en la URL (?q=).
  React.useEffect(() => {
    const t = setTimeout(() => {
      if (text.trim() !== q) void navigate({ search: { q: text.trim() || undefined }, replace: true })
    }, 300)
    return () => clearTimeout(t)
  }, [text, q, navigate])

  const items = list.data?.items ?? []

  return (
    <div className="space-y-8 animate-fade-in">
      <PageHeader
        ribbon={def.ribbon}
        title={def.title}
        description={def.description}
        actions={
          canWrite && (
            <Button size="sm" onClick={() => setDialog({ open: true, parentId: null })}>
              <Plus className="h-3.5 w-3.5" aria-hidden />
              Nuevo proceso
            </Button>
          )
        }
      />

      <div className="relative max-w-md">
        <Search className="pointer-events-none absolute left-3 top-1/2 h-3.5 w-3.5 -translate-y-1/2 text-fg-subtle" aria-hidden />
        <Input
          type="search"
          value={text}
          onChange={(e) => setText(e.target.value)}
          placeholder="Buscar por título o contenido…"
          aria-label="Buscar procesos"
          className="pl-9"
        />
      </div>

      {list.isPending ? (
        <LoadingBlock rows={6} label="Cargando procesos" />
      ) : list.isError ? (
        <ErrorBlock error={list.error} onRetry={() => void list.refetch()} />
      ) : items.length === 0 ? (
        q ? (
          <EmptyState icon={<Search className="h-5 w-5" />} title="Sin resultados" description={`Ningún proceso coincide con «${q}».`} />
        ) : (
          <EmptyState
            icon={<Layers className="h-5 w-5" />}
            title={def.emptyTitle}
            description={def.emptyDescription}
            action={
              canWrite && (
                <Button size="sm" onClick={() => setDialog({ open: true, parentId: null })}>
                  <Plus className="h-3.5 w-3.5" aria-hidden />
                  Crear el primero
                </Button>
              )
            }
          />
        )
      ) : q ? (
        <ul className="divide-y divide-border rounded-lg border border-border bg-elevated" aria-label="Resultados">
          {items.map((p) => (
            <li key={p.id}>
              <Link to="/procesos/$id" params={{ id: p.id }} className="flex items-center gap-3 px-4 py-3 hover:bg-subtle">
                <FileText className="h-4 w-4 text-fg-subtle" aria-hidden />
                <span className="flex-1 truncate text-sm">{p.title}</span>
                <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
                  v{p.version} · {fromNow(p.updatedAt)}
                </span>
              </Link>
            </li>
          ))}
        </ul>
      ) : (
        <div className="space-y-3 rounded-lg border border-border bg-elevated p-3">
          {canWrite && (
            <p className="px-1 font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
              Arrastra para reordenar · desplaza a la derecha para anidar · Alt + flechas con teclado
            </p>
          )}
          <ProcessTreePanel
            items={items}
            tags={tags.data}
            canEdit={canWrite}
            onCreateChild={(parentId) => setDialog({ open: true, parentId })}
          />
          {list.data?.truncated && (
            <p className="px-1 text-xs text-warning">Se muestran los primeros procesos. Usa la búsqueda para encontrar el resto.</p>
          )}
        </div>
      )}

      <NewProcessDialog open={dialog.open} onOpenChange={(open) => setDialog((d) => ({ ...d, open }))} parentId={dialog.parentId} />
    </div>
  )
}
