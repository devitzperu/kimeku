/**
 * Editor Markdown (Milkdown Crepe). Cárgalo con `React.lazy` (ver `./lazy.tsx`):
 * Crepe y sus dependencias pesan varios cientos de KB.
 *
 * Usa `CrepeBuilder` con solo las funciones que Kimeku necesita: el `Crepe` completo
 * arrastra al bundle Mermaid, KaTeX, MDX, IA y Vue aunque estén desactivados.
 */
import { useEffect, useRef, useState } from "react"
import { CrepeBuilder } from "@milkdown/crepe/builder"
import { blockEdit } from "@milkdown/crepe/feature/block-edit"
import { codeMirror } from "@milkdown/crepe/feature/code-mirror"
import { cursor } from "@milkdown/crepe/feature/cursor"
import { imageBlock } from "@milkdown/crepe/feature/image-block"
import { linkTooltip } from "@milkdown/crepe/feature/link-tooltip"
import { listItem } from "@milkdown/crepe/feature/list-item"
import { placeholder as placeholderFeature } from "@milkdown/crepe/feature/placeholder"
import { table } from "@milkdown/crepe/feature/table"
import { toolbar } from "@milkdown/crepe/feature/toolbar"
import { listenerCtx } from "@milkdown/kit/plugin/listener"
import "@milkdown/crepe/theme/common/prosemirror.css"
import "@milkdown/crepe/theme/common/reset.css"
import "@milkdown/crepe/theme/common/block-edit.css"
import "@milkdown/crepe/theme/common/code-mirror.css"
import "@milkdown/crepe/theme/common/cursor.css"
import "@milkdown/crepe/theme/common/image-block.css"
import "@milkdown/crepe/theme/common/link-tooltip.css"
import "@milkdown/crepe/theme/common/list-item.css"
import "@milkdown/crepe/theme/common/placeholder.css"
import "@milkdown/crepe/theme/common/toolbar.css"
import "@milkdown/crepe/theme/common/table.css"
import "@milkdown/crepe/theme/frame.css"
import "@/styles/markdown-editor.css"
import { toast } from "sonner"
import { errorMessage } from "@/api/query"
import { useTheme } from "@/lib/theme"
import { cn } from "@/lib/utils"
import { crepeLocaleEs } from "./markdown-locale"
import { fileUrl, uploadFile } from "./upload"

export interface MarkdownEditorProps {
  value: string
  onChange: (markdown: string) => void
  placeholder?: string
  /** Alto mínimo en px. */
  height?: number
  readOnly?: boolean
  /** Etiqueta accesible del área de edición. */
  ariaLabel?: string
  className?: string
}

async function uploadImage(file: File): Promise<string> {
  try {
    const f = await uploadFile(file)
    return fileUrl(f.id)
  } catch (err) {
    toast.error(errorMessage(err))
    throw err
  }
}

export default function MarkdownEditor({
  value,
  onChange,
  placeholder,
  height = 320,
  readOnly = false,
  ariaLabel = "Editor de contenido",
  className,
}: MarkdownEditorProps) {
  const { resolvedTheme } = useTheme()
  const containerRef = useRef<HTMLDivElement>(null)
  const crepeRef = useRef<CrepeBuilder | null>(null)
  const onChangeRef = useRef(onChange)
  const initialValueRef = useRef(value)
  const lastEmittedRef = useRef(value)
  const placeholderRef = useRef(placeholder)
  const readOnlyRef = useRef(readOnly)
  const ariaLabelRef = useRef(ariaLabel)
  const [ready, setReady] = useState(false)

  useEffect(() => {
    onChangeRef.current = onChange
  }, [onChange])

  useEffect(() => {
    const root = containerRef.current
    if (!root) return
    let cancelled = false
    // Sin MDX (HTML/JSX crudo), IA, Mermaid, LaTeX, barra superior ni frontmatter en la v0.2.
    const crepe = new CrepeBuilder({
      root,
      defaultValue: initialValueRef.current,
      ariaLabel: ariaLabelRef.current,
      locale: crepeLocaleEs,
    })
      .addFeature(cursor)
      .addFeature(listItem)
      .addFeature(linkTooltip)
      .addFeature(imageBlock, {
        onUpload: uploadImage,
        blockOnUpload: uploadImage,
        inlineOnUpload: uploadImage,
        inlineUploadPlaceholderText: "Pega una URL o sube una imagen",
        blockUploadPlaceholderText: "Arrastra, pega una URL o sube una imagen",
        onImageLoadError: () => {
          toast.error("No se pudo cargar la imagen")
        },
      })
      .addFeature(blockEdit)
      .addFeature(placeholderFeature, { text: placeholderRef.current ?? "Escribe aquí… (usa / para insertar bloques)", mode: "doc" })
      .addFeature(toolbar)
      .addFeature(codeMirror)
      .addFeature(table)
    crepe.editor.config((ctx) => {
      ctx.get(listenerCtx).markdownUpdated((_ctx, markdown) => {
        if (markdown === lastEmittedRef.current) return
        lastEmittedRef.current = markdown
        onChangeRef.current(markdown)
      })
    })
    crepe
      .create()
      .then(() => {
        if (cancelled) {
          void crepe.destroy()
          return
        }
        crepeRef.current = crepe
        crepe.setReadonly(readOnlyRef.current)
        setReady(true)
      })
      .catch((e: unknown) => {
        console.error("[MarkdownEditor] no pudo iniciar", e)
        toast.error("El editor no pudo iniciar")
      })
    return () => {
      cancelled = true
      setReady(false)
      if (crepeRef.current === crepe) crepeRef.current = null
      void crepe.destroy()
    }
    // El editor se crea una sola vez; `value` externo no se re-inyecta para no perder el cursor.
  }, [])

  useEffect(() => {
    readOnlyRef.current = readOnly
    crepeRef.current?.setReadonly(readOnly)
  }, [readOnly])

  useEffect(() => {
    if (value !== lastEmittedRef.current) {
      lastEmittedRef.current = value
      initialValueRef.current = value
    }
  }, [value])

  return (
    <div
      data-theme={resolvedTheme}
      className={cn(
        "kimeku-md-editor relative rounded-md border border-border bg-elevated focus-within:border-accent-border",
        !ready && "animate-pulse",
        className,
      )}
      style={{ minHeight: height }}
    >
      <div ref={containerRef} style={{ minHeight: height }} />
    </div>
  )
}
