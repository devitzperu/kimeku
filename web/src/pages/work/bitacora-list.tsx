import { Link, useNavigate, useSearch } from "@tanstack/react-router"
import { BookOpen, Loader2, Paperclip, Plus } from "lucide-react"
import { useBitacoraList } from "@/api/bitacora"
import { useRole, useUsers } from "@/api/lookups"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { ErrorBlock, fmtDate, fromNow, LoadingBlock } from "@/components/work/common"
import { ProcessPicker } from "@/components/work/process-picker"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { SECTIONS } from "@/pages/sections"

const ALL = "__all__"

export function BitacoraListPage() {
  const def = SECTIONS.bitacora
  const filters = useSearch({ from: "/_app/bitacora" })
  const navigate = useNavigate({ from: "/bitacora" })
  const { canWrite } = useRole()
  const users = useUsers()
  const list = useBitacoraList(filters)
  const items = list.data?.pages.flatMap((p) => p.items) ?? []
  const setFilter = (patch: Partial<typeof filters>) => void navigate({ search: { ...filters, ...patch }, replace: true })
  const filtered = Boolean(filters.processId || filters.authorId)

  return (
    <div className="space-y-8 animate-fade-in">
      <PageHeader
        ribbon={def.ribbon}
        title={def.title}
        description={def.description}
        actions={
          canWrite && (
            <Button asChild size="sm">
              <Link to="/bitacora/nueva" search={{ processId: filters.processId }}>
                <Plus className="h-3.5 w-3.5" aria-hidden />
                Nueva entrada
              </Link>
            </Button>
          )
        }
      />

      <fieldset className="grid gap-3 sm:grid-cols-2 lg:max-w-2xl" aria-label="Filtros">
        <ProcessPicker
          value={filters.processId ?? null}
          onChange={(processId) => setFilter({ processId: processId ?? undefined })}
          allowNone
          noneLabel="Todos los procesos"
          ariaLabel="Filtrar por proceso"
        />
        <Select value={filters.authorId ?? ALL} onValueChange={(v) => setFilter({ authorId: v === ALL ? undefined : v })}>
          <SelectTrigger aria-label="Filtrar por autor">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={ALL}>Todas las personas</SelectItem>
            {(users.data ?? []).map((u) => (
              <SelectItem key={u.id} value={u.id}>
                {u.name}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </fieldset>

      {list.isPending ? (
        <LoadingBlock rows={5} label="Cargando bitácora" />
      ) : list.isError ? (
        <ErrorBlock error={list.error} onRetry={() => void list.refetch()} />
      ) : items.length === 0 ? (
        <EmptyState
          icon={<BookOpen className="h-5 w-5" />}
          title={filtered ? "Sin resultados" : def.emptyTitle}
          description={filtered ? "Ninguna entrada coincide con los filtros." : def.emptyDescription}
        />
      ) : (
        <div className="space-y-3">
          <ul className="space-y-2">
            {items.map((b) => (
              <li key={b.id}>
                <Link to="/bitacora/$id" params={{ id: b.id }} className="block rounded-lg border border-border bg-elevated px-4 py-3 transition-colors hover:border-accent-border">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-medium">{b.title}</span>
                    <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">v{b.version}</span>
                    {b.attachmentCount > 0 && (
                      <span className="inline-flex items-center gap-1 text-xs text-fg-subtle">
                        <Paperclip className="h-3 w-3" aria-hidden />
                        {b.attachmentCount}
                      </span>
                    )}
                    <span className="ml-auto text-xs text-fg-muted" title={fmtDate(b.updatedAt)}>
                      {b.authorName ?? "—"} · {fromNow(b.updatedAt)}
                    </span>
                  </div>
                  {b.processes.length > 0 && (
                    <div className="mt-2 flex flex-wrap gap-1">
                      {b.processes.map((p) => (
                        <Badge key={p.id} variant="outline">
                          {p.title}
                        </Badge>
                      ))}
                    </div>
                  )}
                </Link>
              </li>
            ))}
          </ul>
          {list.hasNextPage && (
            <div className="flex justify-center">
              <Button variant="outline" size="sm" onClick={() => void list.fetchNextPage()} disabled={list.isFetchingNextPage}>
                {list.isFetchingNextPage && <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden />}
                Cargar más
              </Button>
            </div>
          )}
        </div>
      )}
    </div>
  )
}
