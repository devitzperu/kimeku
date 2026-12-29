import * as React from "react"
import { Code2, Plus, Trash2 } from "lucide-react"
import type { Schemas } from "@/api/client"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Textarea } from "@/components/ui/textarea"

export type CodeBlockView = Schemas["CodeBlockView"]
export type CodeBlockInput = Schemas["CodeBlockInput"]

/** Bloque en edición (clave local estable para React). */
export type CodeBlockDraft = CodeBlockInput & { key: string }

export const toDrafts = (blocks: CodeBlockView[]): CodeBlockDraft[] =>
  blocks
    .toSorted((a, b) => a.position - b.position)
    .map((b) => ({ key: b.id, id: b.id, language: b.language, code: b.code, description: b.description ?? null, path: b.path ?? null }))

export const fromDrafts = (drafts: CodeBlockDraft[]): CodeBlockInput[] =>
  drafts.map(({ key: _key, ...b }, i) => ({
    ...b,
    language: b.language.trim() || "text",
    path: b.path?.trim() || null,
    description: b.description?.trim() || null,
    position: i,
  }))

export function CodeBlocksView({ blocks }: { blocks: CodeBlockView[] }) {
  if (blocks.length === 0) return <p className="text-sm text-fg-subtle italic">Sin bloques de código</p>
  return (
    <ul className="space-y-3" aria-label="Bloques de código">
      {blocks
        .toSorted((a, b) => a.position - b.position)
        .map((b) => (
          <li key={b.id} className="overflow-hidden rounded-md border border-border bg-elevated">
            <div className="flex flex-wrap items-center gap-2 border-b border-border bg-muted/60 px-3 py-1.5 font-mono text-[10px] uppercase tracking-wider text-fg-muted">
              <Code2 className="h-3 w-3" aria-hidden />
              <span>{b.language}</span>
              {b.path && <span className="normal-case text-fg">{b.path}</span>}
              {b.lastCommitSha && <span className="ml-auto">commit {b.lastCommitSha.slice(0, 7)}</span>}
            </div>
            {b.description && <p className="px-3 pt-2 text-xs text-fg-muted">{b.description}</p>}
            <pre className="max-h-96 overflow-auto p-3 font-mono text-xs leading-relaxed">
              <code>{b.code}</code>
            </pre>
          </li>
        ))}
    </ul>
  )
}

export function CodeBlocksEditor({ blocks, onChange }: { blocks: CodeBlockDraft[]; onChange: (b: CodeBlockDraft[]) => void }) {
  const update = (i: number, patch: Partial<CodeBlockDraft>) => onChange(blocks.map((b, j) => (j === i ? { ...b, ...patch } : b)))
  return (
    <div className="space-y-3">
      {blocks.map((b, i) => (
        <CodeBlockRow key={b.key} n={i + 1} block={b} onChange={(p) => update(i, p)} onRemove={() => onChange(blocks.filter((_, j) => j !== i))} />
      ))}
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={() => onChange([...blocks, { key: crypto.randomUUID(), language: "sql", code: "", path: null, description: null }])}
      >
        <Plus className="h-3.5 w-3.5" aria-hidden />
        Añadir bloque de código
      </Button>
    </div>
  )
}

function CodeBlockRow({ n, block, onChange, onRemove }: { n: number; block: CodeBlockDraft; onChange: (p: Partial<CodeBlockDraft>) => void; onRemove: () => void }) {
  const id = React.useId()
  return (
    <fieldset className="space-y-2 rounded-md border border-border bg-elevated p-3" aria-label={`Bloque de código ${n}`}>
      <div className="grid gap-2 sm:grid-cols-[140px_1fr_auto]">
        <div className="space-y-1">
          <Label htmlFor={`${id}-lang`}>Lenguaje</Label>
          <Input id={`${id}-lang`} value={block.language} onChange={(e) => onChange({ language: e.target.value })} className="font-mono text-xs" maxLength={40} />
        </div>
        <div className="space-y-1">
          <Label htmlFor={`${id}-path`}>Ruta en el repositorio (opcional)</Label>
          <Input id={`${id}-path`} value={block.path ?? ""} onChange={(e) => onChange({ path: e.target.value })} className="font-mono text-xs" placeholder="scripts/cierre.sql" />
        </div>
        <Button type="button" variant="ghost" size="icon-sm" className="self-end text-danger" onClick={onRemove} aria-label={`Quitar bloque ${n}`}>
          <Trash2 className="h-3 w-3" />
        </Button>
      </div>
      <Input aria-label={`Descripción del bloque ${n}`} value={block.description ?? ""} onChange={(e) => onChange({ description: e.target.value })} placeholder="Para qué sirve" />
      <Textarea
        aria-label={`Código del bloque ${n}`}
        value={block.code ?? ""}
        onChange={(e) => onChange({ code: e.target.value })}
        className="min-h-[120px] font-mono text-xs"
        spellCheck={false}
      />
    </fieldset>
  )
}
