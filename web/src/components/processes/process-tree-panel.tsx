import * as React from "react"
import { useQueryClient } from "@tanstack/react-query"
import { buildTree, moveProcess, type ProcessListItem, processKeys, reorderProcesses } from "@/api/processes"
import { ProcessTree, type TreeChange, type TreeNode } from "./process-tree"

/** Llama a la API correspondiente a un cambio del árbol (mover de padre o reordenar hermanos). */
export async function applyTreeChange(change: TreeChange): Promise<void> {
  if (change.type === "reorder") {
    await reorderProcesses(change.parentId, change.orderedIds)
  } else {
    await moveProcess(change.id, change.toParentId, change.index)
  }
}

/**
 * Árbol de procesos conectado a la API: arrastrar (o Alt + flechas) llama a
 * `POST /api/processes/{id}/move` o `POST /api/processes/reorder`. Si falla, el árbol
 * vuelve a su estado anterior (lo hace `ProcessTree`) y se recarga la lista.
 */
export function ProcessTreePanel({
  items,
  tags,
  canEdit,
  onCreateChild,
  renderLabel,
}: {
  items: ProcessListItem[]
  tags?: { id: string; name: string; color: string }[]
  canEdit: boolean
  onCreateChild?: (parentId: string) => void
  renderLabel?: (node: TreeNode) => React.ReactNode
}) {
  const qc = useQueryClient()
  const tree = React.useMemo(() => buildTree(items, tags ? new Map(tags.map((t) => [t.id, t])) : undefined), [items, tags])

  const onChange = React.useCallback(
    async (change: TreeChange) => {
      try {
        await applyTreeChange(change)
      } finally {
        void qc.invalidateQueries({ queryKey: processKeys.all })
      }
    },
    [qc],
  )

  return (
    <ProcessTree
      nodes={tree}
      canEdit={canEdit}
      onChange={onChange}
      onCreateChild={canEdit ? onCreateChild : undefined}
      renderLabel={renderLabel}
    />
  )
}
