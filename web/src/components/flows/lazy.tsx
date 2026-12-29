import * as React from "react"
import type { FlowEditorProps } from "./flow-editor"

const Editor = React.lazy(() => import("./flow-editor"))

/** Editor de flows cargado bajo demanda (xyflow va en un chunk aparte). */
export function LazyFlowEditor(props: FlowEditorProps) {
  return (
    <React.Suspense
      fallback={
        <div className="h-[640px] rounded-lg border border-border bg-elevated animate-pulse" aria-busy="true" aria-label="Cargando editor de flujos" />
      }
    >
      <Editor {...props} />
    </React.Suspense>
  )
}
