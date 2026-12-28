import { Download, FileText, Undo2, X } from "lucide-react"
import type { Schemas } from "@/api/client"
import { FileUpload, humanSize, type UploadedFile } from "@/components/shared/file-upload"
import { fileUrl } from "@/components/shared/upload"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"

export type AttachmentView = Schemas["AttachmentView"]

const hrefOf = (a: AttachmentView) => (a.url.startsWith("/") ? a.url : fileUrl(a.fileId))

/** Lista de adjuntos con enlace de descarga. */
export function AttachmentList({ items, emptyText = "Sin adjuntos" }: { items: AttachmentView[]; emptyText?: string }) {
  if (items.length === 0) return <p className="text-sm text-fg-subtle italic">{emptyText}</p>
  return (
    <ul className="space-y-1" aria-label="Adjuntos">
      {items.map((a) => (
        <li key={a.fileId} className="flex items-center gap-2 rounded-md border border-border bg-elevated px-3 py-2 text-sm">
          <FileText className="h-4 w-4 shrink-0 text-fg-muted" aria-hidden />
          <a href={hrefOf(a)} className="flex-1 truncate hover:text-accent" download={a.originalName}>
            {a.originalName}
          </a>
          <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">{humanSize(a.sizeBytes)}</span>
          <a href={hrefOf(a)} download={a.originalName} aria-label={`Descargar ${a.originalName}`} className="text-fg-subtle hover:text-fg">
            <Download className="h-3.5 w-3.5" aria-hidden />
          </a>
        </li>
      ))}
    </ul>
  )
}

/**
 * Edición de adjuntos: los existentes se pueden marcar para quitar (`removed`) y los nuevos
 * se suben con `POST /api/files` (`added`). La página envía los ids a la API.
 */
export function AttachmentsEditor({
  existing,
  removed,
  onRemovedChange,
  added,
  onAddedChange,
  disabled,
}: {
  existing: AttachmentView[]
  removed: string[]
  onRemovedChange: (ids: string[]) => void
  added: UploadedFile[]
  onAddedChange: (files: UploadedFile[]) => void
  disabled?: boolean
}) {
  return (
    <div className="space-y-2">
      {existing.length > 0 && (
        <ul className="space-y-1" aria-label="Adjuntos actuales">
          {existing.map((a) => {
            const isRemoved = removed.includes(a.fileId)
            return (
              <li
                key={a.fileId}
                className={cn("flex items-center gap-2 rounded-md border border-border bg-elevated px-3 py-2 text-sm", isRemoved && "opacity-50 line-through")}
              >
                <FileText className="h-4 w-4 shrink-0 text-fg-muted" aria-hidden />
                <span className="flex-1 truncate">{a.originalName}</span>
                <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">{humanSize(a.sizeBytes)}</span>
                <Button
                  type="button"
                  variant="ghost"
                  size="icon-sm"
                  disabled={disabled}
                  aria-label={isRemoved ? `Conservar ${a.originalName}` : `Quitar ${a.originalName}`}
                  onClick={() => onRemovedChange(isRemoved ? removed.filter((r) => r !== a.fileId) : [...removed, a.fileId])}
                >
                  {isRemoved ? <Undo2 className="h-3 w-3" /> : <X className="h-3 w-3" />}
                </Button>
              </li>
            )
          })}
        </ul>
      )}
      <FileUpload files={added} onFilesChange={onAddedChange} disabled={disabled} />
    </div>
  )
}
