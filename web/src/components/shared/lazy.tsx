import * as React from "react"
import type { MarkdownEditorProps } from "./markdown-editor"

const LazyEditor = React.lazy(() => import("./markdown-editor"))

/** Editor Markdown cargado bajo demanda (chunk aparte). */
export function MarkdownEditor(props: MarkdownEditorProps) {
  const height = props.height ?? 320
  return (
    <React.Suspense
      fallback={
        <div
          className="rounded-md border border-border bg-elevated animate-pulse"
          style={{ minHeight: height }}
          aria-busy="true"
          aria-label="Cargando editor"
        />
      }
    >
      <LazyEditor {...props} />
    </React.Suspense>
  )
}
