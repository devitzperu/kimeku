/**
 * Utilidades puras del árbol de procesos (aplanar, proyectar profundidad al arrastrar,
 * mover nodos). Basado en el patrón "sortable tree" de dnd-kit.
 */

export type TreeNode = {
  id: string
  title: string
  version?: number
  tags?: { id: string; name: string; color: string }[]
  children?: TreeNode[]
}

export type FlatNode = {
  id: string
  node: TreeNode
  parentId: string | null
  depth: number
  /** Posición entre sus hermanos. */
  index: number
}

export function flatten(tree: TreeNode[], collapsed: ReadonlySet<string> = new Set(), parentId: string | null = null, depth = 0): FlatNode[] {
  const out: FlatNode[] = []
  tree.forEach((node, index) => {
    out.push({ id: node.id, node, parentId, depth, index })
    if (node.children?.length && !collapsed.has(node.id)) out.push(...flatten(node.children, collapsed, node.id, depth + 1))
  })
  return out
}

/** Quita de la lista los descendientes de `ids` (para no soltar un nodo dentro de sí mismo). */
export function removeChildrenOf(items: FlatNode[], ids: string[]): FlatNode[] {
  const excluded = new Set(ids)
  return items.filter((it) => {
    if (it.parentId && excluded.has(it.parentId)) {
      if (it.node.children?.length) excluded.add(it.id)
      return false
    }
    return true
  })
}

export function arrayMove<T>(arr: T[], from: number, to: number): T[] {
  const copy = arr.slice()
  const [item] = copy.splice(from, 1)
  if (item !== undefined) copy.splice(to, 0, item)
  return copy
}

export type Projection = { depth: number; parentId: string | null; minDepth: number; maxDepth: number }

/**
 * Profundidad y padre resultantes si `activeId` se suelta sobre `overId` con un desplazamiento
 * horizontal `offsetX` (cada `indent` px es un nivel).
 */
export function getProjection(items: FlatNode[], activeId: string, overId: string, offsetX: number, indent: number): Projection {
  const overIndex = items.findIndex((i) => i.id === overId)
  const activeIndex = items.findIndex((i) => i.id === activeId)
  const active = items[activeIndex]
  if (!active || overIndex < 0) return { depth: 0, parentId: null, minDepth: 0, maxDepth: 0 }
  const moved = arrayMove(items, activeIndex, overIndex)
  const prev = moved[overIndex - 1]
  const next = moved[overIndex + 1]
  const dragDepth = Math.round(offsetX / indent)
  const projected = active.depth + dragDepth
  const maxDepth = prev ? prev.depth + 1 : 0
  const minDepth = next ? next.depth : 0
  const depth = Math.min(Math.max(projected, minDepth), maxDepth)

  const parentId = (() => {
    if (depth === 0 || !prev) return null
    if (depth === prev.depth) return prev.parentId
    if (depth > prev.depth) return prev.id
    const ancestor = moved
      .slice(0, overIndex)
      .toReversed()
      .find((it) => it.depth === depth)
    return ancestor?.parentId ?? null
  })()
  return { depth, parentId, minDepth, maxDepth }
}

export function findNode(tree: TreeNode[], id: string, parentId: string | null = null): { node: TreeNode; parentId: string | null; index: number } | null {
  for (let i = 0; i < tree.length; i++) {
    const n = tree[i]!
    if (n.id === id) return { node: n, parentId, index: i }
    if (n.children?.length) {
      const found = findNode(n.children, id, n.id)
      if (found) return found
    }
  }
  return null
}

export function isDescendant(tree: TreeNode[], ancestorId: string, id: string): boolean {
  const anc = findNode(tree, ancestorId)
  if (!anc) return false
  return Boolean(anc.node.children && findNode(anc.node.children, id))
}

export function childrenOf(tree: TreeNode[], parentId: string | null): TreeNode[] {
  if (parentId === null) return tree
  return findNode(tree, parentId)?.node.children ?? []
}

export function siblingIds(tree: TreeNode[], parentId: string | null): string[] {
  return childrenOf(tree, parentId).map((n) => n.id)
}

function removeNode(tree: TreeNode[], id: string): [TreeNode[], TreeNode | null] {
  let removed: TreeNode | null = null
  const walk = (nodes: TreeNode[]): TreeNode[] =>
    nodes.flatMap((n) => {
      if (n.id === id) {
        removed = n
        return []
      }
      return n.children ? [{ ...n, children: walk(n.children) }] : [n]
    })
  const next = walk(tree)
  return [next, removed]
}

function insertNode(tree: TreeNode[], node: TreeNode, parentId: string | null, index: number): TreeNode[] {
  if (parentId === null) {
    const copy = tree.slice()
    copy.splice(Math.max(0, Math.min(index, copy.length)), 0, node)
    return copy
  }
  return tree.map((n) => {
    if (n.id === parentId) {
      const kids = (n.children ?? []).slice()
      kids.splice(Math.max(0, Math.min(index, kids.length)), 0, node)
      return { ...n, children: kids }
    }
    return n.children ? { ...n, children: insertNode(n.children, node, parentId, index) } : n
  })
}

/** Mueve `id` para que quede como hijo `index` de `parentId`. Rechaza ciclos (devuelve el árbol igual). */
export function moveNode(tree: TreeNode[], id: string, parentId: string | null, index: number): TreeNode[] {
  if (parentId === id || (parentId && isDescendant(tree, id, parentId))) return tree
  const [without, node] = removeNode(tree, id)
  if (!node) return tree
  return insertNode(without, node, parentId, index)
}

/** Cambio resultante de un movimiento, para avisar a la API. */
export type TreeChange =
  | { type: "reorder"; parentId: string | null; orderedIds: string[] }
  | { type: "move"; id: string; fromParentId: string | null; toParentId: string | null; index: number; orderedIds: string[] }

export function describeChange(before: TreeNode[], after: TreeNode[], id: string): TreeChange | null {
  const a = findNode(before, id)
  const b = findNode(after, id)
  if (!a || !b) return null
  if (a.parentId !== b.parentId) {
    return { type: "move", id, fromParentId: a.parentId, toParentId: b.parentId, index: b.index, orderedIds: siblingIds(after, b.parentId) }
  }
  if (a.index !== b.index) return { type: "reorder", parentId: b.parentId, orderedIds: siblingIds(after, b.parentId) }
  return null
}

/** Movimientos por teclado (Alt + flechas). */
export function keyboardMove(tree: TreeNode[], id: string, dir: "up" | "down" | "indent" | "outdent"): TreeNode[] {
  const loc = findNode(tree, id)
  if (!loc) return tree
  const siblings = childrenOf(tree, loc.parentId)
  switch (dir) {
    case "up":
      return loc.index > 0 ? moveNode(tree, id, loc.parentId, loc.index - 1) : tree
    case "down":
      return loc.index < siblings.length - 1 ? moveNode(tree, id, loc.parentId, loc.index + 1) : tree
    case "indent": {
      const prev = siblings[loc.index - 1]
      return prev ? moveNode(tree, id, prev.id, prev.children?.length ?? 0) : tree
    }
    case "outdent": {
      if (loc.parentId === null) return tree
      const parent = findNode(tree, loc.parentId)
      return parent ? moveNode(tree, id, parent.parentId, parent.index + 1) : tree
    }
  }
}
