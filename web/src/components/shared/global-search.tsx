import * as React from "react"
import { useQuery } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { Building2, Clock, FileText, ListTodo, NotebookPen, Search, Workflow, type LucideIcon } from "lucide-react"
import { api, type Schemas, unwrap } from "@/api/client"
import { Button } from "@/components/ui/button"
import {
  CommandDialog,
  CommandEmpty,
  CommandGroup,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command"
import { Skeleton } from "@/components/ui/skeleton"

type SearchHit = Schemas["SearchHit"]
type SearchHitType = "process" | "flow" | "todo" | "bitacora" | "historial" | "client"

const DEBOUNCE_MS = 300

const TYPE_META: Record<SearchHitType, { label: string; icon: LucideIcon; href: (id: string) => string }> = {
  process: { label: "Procesos", icon: FileText, href: (id) => `/procesos/${id}` },
  flow: { label: "Flujos", icon: Workflow, href: (id) => `/flows/${id}` },
  todo: { label: "Actividades", icon: ListTodo, href: (id) => `/todos/${id}` },
  bitacora: { label: "Bitácora", icon: NotebookPen, href: (id) => `/bitacora/${id}` },
  historial: { label: "Historial", icon: Clock, href: (id) => `/historial/${id}` },
  client: { label: "Clientes", icon: Building2, href: (id) => `/clientes/${id}` },
}

const isKnownType = (t: string): t is SearchHitType => t in TYPE_META

/** Enlace del resultado: el que da el servidor si es una ruta interna; si no, el de su tipo. */
export function hitHref(hit: SearchHit): string {
  if (hit.href.startsWith("/") && !hit.href.startsWith("//")) return hit.href
  return isKnownType(hit.type) ? TYPE_META[hit.type].href(encodeURIComponent(hit.id)) : "/"
}

function useDebounced<T>(value: T, ms: number): T {
  const [v, setV] = React.useState(value)
  React.useEffect(() => {
    const t = setTimeout(() => setV(value), ms)
    return () => clearTimeout(t)
  }, [value, ms])
  return v
}

function groupHits(hits: SearchHit[]): [SearchHitType, SearchHit[]][] {
  const map = new Map<SearchHitType, SearchHit[]>()
  for (const h of hits) {
    if (!isKnownType(h.type)) continue
    map.set(h.type, [...(map.get(h.type) ?? []), h])
  }
  return [...map.entries()]
}

/** Buscador global (Ctrl/⌘ + K) sobre `GET /api/search?q=`. */
export function GlobalSearch() {
  const navigate = useNavigate()
  const [open, setOpen] = React.useState(false)
  const [query, setQuery] = React.useState("")
  const q = useDebounced(query.trim(), DEBOUNCE_MS)
  const enabled = open && q.length >= 2

  const { data, isFetching } = useQuery({
    queryKey: ["search", q],
    queryFn: ({ signal }) => unwrap(api.GET("/api/search", { params: { query: { q } }, signal })),
    enabled,
    staleTime: 15_000,
  })

  React.useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault()
        setOpen((v) => !v)
      }
    }
    window.addEventListener("keydown", onKey)
    return () => window.removeEventListener("keydown", onKey)
  }, [])

  const go = (href: string) => {
    setOpen(false)
    setQuery("")
    void navigate({ to: href })
  }

  const hits = enabled ? (data?.results ?? []) : []
  const typing = query.trim() !== q
  const loading = enabled && (isFetching || typing) && hits.length === 0

  return (
    <>
      <Button
        variant="outline"
        size="sm"
        className="w-full justify-start gap-2 text-fg-subtle font-normal"
        onClick={() => setOpen(true)}
        aria-keyshortcuts="Control+K Meta+K"
      >
        <Search className="h-4 w-4" aria-hidden />
        <span className="hidden sm:inline">Buscar procesos, bitácora…</span>
        <span className="sm:hidden">Buscar</span>
        <kbd className="ml-auto hidden sm:flex items-center font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
          Ctrl K
        </kbd>
      </Button>

      <CommandDialog
        open={open}
        onOpenChange={setOpen}
        title="Buscador"
        description="Busca procesos, flujos, bitácora, actividades y clientes"
        shouldFilter={false}
      >
        <CommandInput placeholder="Buscar procesos, bitácora, actividades, clientes…" value={query} onValueChange={setQuery} />
        <CommandList>
          {query.trim().length < 2 && (
            <CommandGroup heading="Accesos rápidos">
              <CommandItem onSelect={() => go("/procesos")}>
                <FileText className="text-fg-subtle" aria-hidden />
                Ir a procesos
              </CommandItem>
              <CommandItem onSelect={() => go("/todos")}>
                <ListTodo className="text-fg-subtle" aria-hidden />
                Ir a actividades
              </CommandItem>
              <CommandItem onSelect={() => go("/bitacora")}>
                <NotebookPen className="text-fg-subtle" aria-hidden />
                Ir a bitácora
              </CommandItem>
              <CommandItem onSelect={() => go("/flows")}>
                <Workflow className="text-fg-subtle" aria-hidden />
                Ir a flujos
              </CommandItem>
            </CommandGroup>
          )}

          {loading && (
            <div className="p-3 space-y-2" aria-busy="true" aria-label="Cargando resultados">
              <Skeleton className="h-3 w-20" />
              <Skeleton className="h-8 w-4/5" />
              <Skeleton className="h-8 w-3/5" />
            </div>
          )}

          {enabled && !loading && !isFetching && hits.length === 0 && (
            <CommandEmpty>Sin resultados para “{q}”</CommandEmpty>
          )}

          {groupHits(hits).map(([type, items]) => {
            const meta = TYPE_META[type]
            return (
              <CommandGroup key={type} heading={meta.label}>
                {items.map((hit) => (
                  <CommandItem key={`${type}-${hit.id}`} value={`${type}-${hit.id}`} onSelect={() => go(hitHref(hit))}>
                    <meta.icon className="text-fg-subtle shrink-0" aria-hidden />
                    <div className="flex min-w-0 flex-col">
                      <span className="truncate">{hit.title}</span>
                      {hit.snippet && <Snippet html={hit.snippet} />}
                    </div>
                  </CommandItem>
                ))}
              </CommandGroup>
            )
          })}
        </CommandList>
      </CommandDialog>
    </>
  )
}

const ENTITIES: Record<string, string> = { "&amp;": "&", "&lt;": "<", "&gt;": ">", "&quot;": '"', "&#39;": "'", "&#x27;": "'", "&#x2F;": "/" }
const decode = (s: string) => s.replace(/&(?:amp|lt|gt|quot|#39|#x27|#x2F);/g, (m) => ENTITIES[m] ?? m)

/** Partes del fragmento del servidor (HTML escapado salvo `<mark>`), sin usar innerHTML. */
export function snippetParts(html: string): { text: string; mark: boolean }[] {
  const out: { text: string; mark: boolean }[] = []
  let mark = false
  for (const piece of html.split(/(<mark>|<\/mark>)/)) {
    if (piece === "<mark>") mark = true
    else if (piece === "</mark>") mark = false
    else if (piece) out.push({ text: decode(piece), mark })
  }
  return out
}

function Snippet({ html }: { html: string }) {
  return (
    <span className="truncate text-xs text-fg-subtle">
      {snippetParts(html).map((p, i) =>
        p.mark ? (
          <mark key={i} className="rounded-xs bg-accent-subtle px-0.5 text-accent">
            {p.text}
          </mark>
        ) : (
          <React.Fragment key={i}>{p.text}</React.Fragment>
        ),
      )}
    </span>
  )
}
