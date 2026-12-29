import * as React from "react"
import { FileCode, FileImage, FileText, Loader2, Upload, X } from "lucide-react"
import { toast } from "sonner"
import { errorMessage } from "@/api/query"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"
import { type UploadedFile, uploadFile } from "./upload"

export type { UploadedFile }

interface FileUploadProps {
  /** Archivos ya subidos (controlado). */
  files: UploadedFile[]
  /** Recibe la lista completa; los ids (`files.map(f => f.id)`) son lo que se envía a la API. */
  onFilesChange: (files: UploadedFile[]) => void
  accept?: string
  multiple?: boolean
  maxFiles?: number
  /** Tamaño máximo por archivo en bytes (validación local; el servidor valida de nuevo). */
  maxSize?: number
  disabled?: boolean
  id?: string
  hint?: string
}

/**
 * Sube archivos con `POST /api/files` (multipart) y devuelve sus ids.
 * Accesible con teclado: la zona es un botón; también acepta arrastrar y soltar.
 */
export function FileUpload({
  files,
  onFilesChange,
  accept,
  multiple = true,
  maxFiles = 10,
  maxSize = 25 * 1024 * 1024,
  disabled = false,
  id,
  hint = "imágenes · pdf · texto · zip",
}: FileUploadProps) {
  const [uploading, setUploading] = React.useState(false)
  const [dragOver, setDragOver] = React.useState(false)
  const inputRef = React.useRef<HTMLInputElement>(null)
  const autoId = React.useId()
  const inputId = id ?? autoId

  async function handle(fileList: FileList | null) {
    if (!fileList?.length || disabled) return
    const list = Array.from(fileList)
    if (files.length + list.length > maxFiles) {
      toast.error(`Máximo ${maxFiles} archivos`)
      return
    }
    setUploading(true)
    try {
      const uploaded: UploadedFile[] = []
      for (const f of list) {
        if (f.size > maxSize) {
          toast.error(`${f.name}: supera ${humanSize(maxSize)}`)
          continue
        }
        try {
          uploaded.push(await uploadFile(f))
        } catch (err) {
          toast.error(`${f.name}: ${errorMessage(err)}`)
        }
      }
      if (uploaded.length) {
        onFilesChange([...files, ...uploaded])
        toast.success(uploaded.length === 1 ? "Archivo subido" : `${uploaded.length} archivos subidos`)
      }
    } finally {
      setUploading(false)
      if (inputRef.current) inputRef.current.value = ""
    }
  }

  return (
    <div className="space-y-2">
      <div
        onDrop={(e) => {
          e.preventDefault()
          setDragOver(false)
          void handle(e.dataTransfer.files)
        }}
        onDragOver={(e) => {
          e.preventDefault()
          setDragOver(true)
        }}
        onDragLeave={() => setDragOver(false)}
        className={cn(
          "relative flex flex-col items-center justify-center gap-2 rounded-lg border border-dashed border-border bg-muted/40 px-6 py-8 text-center transition-colors focus-within:border-accent-border hover:border-accent-border",
          dragOver && "border-accent bg-accent-subtle",
          (uploading || disabled) && "opacity-60 pointer-events-none",
        )}
      >
        <input
          ref={inputRef}
          id={inputId}
          type="file"
          accept={accept}
          multiple={multiple}
          onChange={(e) => void handle(e.target.files)}
          className="absolute inset-0 cursor-pointer opacity-0"
          disabled={uploading || disabled}
          aria-describedby={`${inputId}-hint`}
        />
        {uploading ? (
          <Loader2 className="h-5 w-5 animate-spin text-accent" aria-hidden />
        ) : (
          <Upload className="h-5 w-5 text-fg-muted" aria-hidden />
        )}
        <p className="text-sm">
          <span className="font-medium">{uploading ? "Subiendo…" : "Arrastra archivos"}</span>
          {!uploading && <span className="text-fg-muted"> o haz clic para seleccionar</span>}
        </p>
        <p id={`${inputId}-hint`} className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">
          {hint} · máx. {humanSize(maxSize)}
        </p>
      </div>

      {files.length > 0 && (
        <ul className="space-y-1" aria-label="Archivos adjuntos">
          {files.map((f) => (
            <li key={f.id} className="flex items-center gap-2 rounded-md border border-border bg-elevated px-3 py-2 text-sm">
              {iconFor(f.mimeType)}
              <span className="flex-1 truncate">{f.originalName}</span>
              <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle">{humanSize(f.sizeBytes)}</span>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                onClick={() => onFilesChange(files.filter((x) => x.id !== f.id))}
                aria-label={`Quitar ${f.originalName}`}
                disabled={disabled}
              >
                <X className="h-3 w-3" />
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

function iconFor(mime: string) {
  if (mime.startsWith("image/")) return <FileImage className="h-4 w-4 text-fg-muted shrink-0" aria-hidden />
  if (mime.includes("sql") || mime.includes("json") || mime.includes("text"))
    return <FileCode className="h-4 w-4 text-fg-muted shrink-0" aria-hidden />
  return <FileText className="h-4 w-4 text-fg-muted shrink-0" aria-hidden />
}

export function humanSize(bytes: number) {
  if (bytes < 1024) return `${bytes} B`
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`
  return `${(bytes / 1024 / 1024).toFixed(1)} MB`
}
