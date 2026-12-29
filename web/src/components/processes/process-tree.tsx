import * as React from "react"
import {
  type Announcements,
  closestCenter,
  DndContext,
  type DragEndEvent,
  type DragMoveEvent,
  type DragOverEvent,
  type DragStartEvent,
  KeyboardSensor,
  MeasuringStrategy,
  PointerSensor,
  type UniqueIdentifier,
  useSensor,
  useSensors,
} from "@dnd-kit/core"
import { SortableContext, sortableKeyboardCoordinates, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable"
import { CSS } from "@dnd-kit/utilities"
import { Link } from "@tanstack/react-router"
import { ChevronDown, ChevronRight, FileText, GripVertical, Plus } from "lucide-react"
import { toast } from "sonner"
import { errorMessage } from "@/api/query"
import { Button } from "@/components/ui/button"
import { cn } from "@/lib/utils"
import {
  arrayMove,
  describeChange,
  type FlatNode,
  flatten,
  findNode,
  getProjection,
  keyboardMove,
  moveNode,
  type Projection,
  removeChildrenOf,
  type TreeChange,
  type TreeNode,
} from "./tree-utils"

export type { TreeChange, TreeNode }

const INDENT = 20

export interface ProcessTreeProps {
  nodes: TreeNode[]
  canEdit: boolean
  /**
   * Se llama tras soltar (o mover con teclado). Si devuelve una promesa rechazada,
   * el árbol vuelve a su estado anterior y se muestra el error.
   * - `reorder`: mismo padre, nuevo orden (`orderedIds`).
   * - `move`: cambio de padre (`toParentId`, `index`) y orden final de los nuevos hermanos.
   */
  onChange?: (change: TreeChange, tree: TreeNode[]) => void | Promise<unknown>
  /** Crear un subproceso. Si no se pasa, no se muestra el botón "+". */
  onCreateChild?: (parentId: string) => void
  /** Enlace de cada nodo (por defecto `/procesos/:id`). */
  renderLabel?: (node: TreeNode) => React.ReactNode
  /** Nodos expandidos al inicio: por defecto, el primer nivel. */
  defaultExpandedDepth?: number
  className?: string
  "aria-label"?: string
}

/**
 * Árbol de procesos con arrastrar y soltar (dnd-kit): reordena entre hermanos y,
 * desplazando horizontalmente, cambia de padre. Con teclado: Alt+↑/↓ reordena,
 * Alt+→ convierte en hijo del anterior, Alt+← sube un nivel. Espacio/Enter sobre el asa
 * inicia el arrastre por teclado (dnd-kit).
 */
export function ProcessTree({
  nodes,
  canEdit,
  onChange,
  onCreateChild,
  renderLabel,
  defaultExpandedDepth = 1,
  className,
  "aria-label": ariaLabel = "Árbol de procesos",
}: ProcessTreeProps) {
  const [tree, setTree] = React.useState<TreeNode[]>(nodes)
  const [sourceNodes, setSourceNodes] = React.useState(nodes)
  const [collapsed, setCollapsed] = React.useState<Set<string>>(() => initialCollapsed(nodes, defaultExpandedDepth))
  const [activeId, setActiveId] = React.useState<string | null>(null)
  const [overId, setOverId] = React.useState<string | null>(null)
  const [offsetX, setOffsetX] = React.useState(0)

  // Si cambian los datos de fuera (refetch), los adoptamos (patrón "derivar estado de props").
  if (sourceNodes !== nodes) {
    setSourceNodes(nodes)
    setTree(nodes)
  }

  const flat = React.useMemo(() => {
    const all = flatten(tree, collapsed)
    return activeId ? removeChildrenOf(all, [activeId]) : all
  }, [tree, collapsed, activeId])

  const projection: Projection | null =
    activeId && overId ? getProjection(flat, activeId, overId, offsetX, INDENT) : null

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 4 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  )

  const commit = React.useCallback(
    async (next: TreeNode[], id: string) => {
      const change = describeChange(tree, next, id)
      if (!change) return
      const prev = tree
      setTree(next)
      if (change.type === "move" && change.toParentId) {
        // Asegura que el nuevo padre quede abierto para ver el nodo movido.
        setCollapsed((c) => {
          const s = new Set(c)
          s.delete(change.toParentId as string)
          return s
        })
      }
      try {
        await onChange?.(change, next)
      } catch (err) {
        setTree(prev)
        toast.error(errorMessage(err) || "No se pudo reordenar")
      }
    },
    [tree, onChange],
  )

  const reset = () => {
    setActiveId(null)
    setOverId(null)
    setOffsetX(0)
    document.body.style.cursor = ""
  }

  const handleDragStart = ({ active }: DragStartEvent) => {
    setActiveId(String(active.id))
    setOverId(String(active.id))
    document.body.style.cursor = "grabbing"
  }
  const handleDragMove = ({ delta }: DragMoveEvent) => setOffsetX(delta.x)
  const handleDragOver = ({ over }: DragOverEvent) => setOverId(over ? String(over.id) : null)
  const handleDragEnd = ({ active, over }: DragEndEvent) => {
    const proj = projection
    reset()
    if (!over || !proj) return
    const id = String(active.id)
    const activeIndex = flat.findIndex((f) => f.id === id)
    const overIndex = flat.findIndex((f) => f.id === String(over.id))
    if (activeIndex < 0 || overIndex < 0) return
    const moved = arrayMove(flat, activeIndex, overIndex)
    const newPos = moved.findIndex((f) => f.id === id)
    let index = moved.slice(0, newPos).filter((f) => f.parentId === proj.parentId && f.id !== id).length
    // Si el nuevo padre está plegado, su contenido no es visible: al final.
    if (proj.parentId && collapsed.has(proj.parentId)) index = findNode(tree, proj.parentId)?.node.children?.length ?? 0
    void commit(moveNode(tree, id, proj.parentId, index), id)
  }

  const onKeyMove = (id: string, dir: "up" | "down" | "indent" | "outdent") => {
    const next = keyboardMove(tree, id, dir)
    if (next !== tree) void commit(next, id)
  }

  const toggle = (id: string) =>
    setCollapsed((c) => {
      const s = new Set(c)
      if (s.has(id)) s.delete(id)
      else s.add(id)
      return s
    })

  const titleOf = (id: UniqueIdentifier) => findNode(tree, String(id))?.node.title ?? String(id)
  const announcements: Announcements = {
    onDragStart: ({ active }) => `Moviendo «${titleOf(active.id)}».`,
    onDragOver: ({ active, over }) => (over ? `«${titleOf(active.id)}» sobre «${titleOf(over.id)}».` : `«${titleOf(active.id)}» fuera de la lista.`),
    onDragEnd: ({ active, over }) => (over ? `«${titleOf(active.id)}» soltado.` : `«${titleOf(active.id)}» sin mover.`),
    onDragCancel: ({ active }) => `Movimiento de «${titleOf(active.id)}» cancelado.`,
  }

  if (tree.length === 0) return null

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCenter}
      measuring={{ droppable: { strategy: MeasuringStrategy.Always } }}
      onDragStart={handleDragStart}
      onDragMove={handleDragMove}
      onDragOver={handleDragOver}
      onDragEnd={handleDragEnd}
      onDragCancel={reset}
      accessibility={{
        announcements,
        screenReaderInstructions: {
          draggable:
            "Para mover un proceso, pulsa espacio o Enter sobre el asa y usa las flechas; vuelve a pulsar espacio para soltar o Escape para cancelar. También: Alt + flechas.",
        },
      }}
    >
      <SortableContext items={flat.map((f) => f.id)} strategy={verticalListSortingStrategy} disabled={!canEdit}>
        <ul className={cn("space-y-0.5", className)} role="tree" aria-label={ariaLabel}>
          {flat.map((item) => (
            <TreeRow
              key={item.id}
              item={item}
              depth={item.id === activeId && projection ? projection.depth : item.depth}
              canEdit={canEdit}
              expanded={!collapsed.has(item.id)}
              onToggle={() => toggle(item.id)}
              onKeyMove={(dir) => onKeyMove(item.id, dir)}
              onCreateChild={onCreateChild}
              renderLabel={renderLabel}
            />
          ))}
        </ul>
      </SortableContext>
    </DndContext>
  )
}

function initialCollapsed(nodes: TreeNode[], expandedDepth: number): Set<string> {
  const s = new Set<string>()
  for (const f of flatten(nodes)) if (f.depth >= expandedDepth && f.node.children?.length) s.add(f.id)
  return s
}

function TreeRow({
  item,
  depth,
  canEdit,
  expanded,
  onToggle,
  onKeyMove,
  onCreateChild,
  renderLabel,
}: {
  item: FlatNode
  depth: number
  canEdit: boolean
  expanded: boolean
  onToggle: () => void
  onKeyMove: (dir: "up" | "down" | "indent" | "outdent") => void
  onCreateChild?: (parentId: string) => void
  renderLabel?: (node: TreeNode) => React.ReactNode
}) {
  const { node } = item
  const hasChildren = (node.children?.length ?? 0) > 0
  const { attributes, listeners, setNodeRef, setActivatorNodeRef, transform, transition, isDragging } = useSortable({
    id: item.id,
    disabled: !canEdit,
  })

  const style: React.CSSProperties = {
    transform: CSS.Translate.toString(transform),
    transition,
    paddingLeft: depth * INDENT,
  }

  const onHandleKeyDown = (e: React.KeyboardEvent) => {
    if (!e.altKey) return
    const map: Record<string, "up" | "down" | "indent" | "outdent"> = {
      ArrowUp: "up",
      ArrowDown: "down",
      ArrowRight: "indent",
      ArrowLeft: "outdent",
    }
    const dir = map[e.key]
    if (dir) {
      e.preventDefault()
      e.stopPropagation()
      onKeyMove(dir)
    }
  }

  return (
    <li
      ref={setNodeRef}
      style={style}
      role="treeitem"
      aria-level={depth + 1}
      aria-expanded={hasChildren ? expanded : undefined}
      aria-selected={false}
      data-id={item.id}
      className={cn("relative", isDragging && "z-10 opacity-60")}
    >
      <div
        className={cn(
          "group flex items-center gap-1 rounded-md hover:bg-subtle transition-colors",
          depth > 0 && "border-l border-border",
          isDragging && "bg-accent-subtle ring-1 ring-accent-border",
        )}
      >
        {canEdit && (
          <button
            type="button"
            ref={setActivatorNodeRef}
            {...attributes}
            {...listeners}
            onKeyDown={(e) => {
              onHandleKeyDown(e)
              if (!e.defaultPrevented) listeners?.onKeyDown?.(e)
            }}
            className="flex h-7 w-5 items-center justify-center rounded-sm text-fg-subtle opacity-40 group-hover:opacity-100 focus-visible:opacity-100 hover:text-fg cursor-grab active:cursor-grabbing touch-none"
            aria-label={`Mover «${node.title}»`}
            aria-roledescription="asa de arrastre"
          >
            <GripVertical className="h-3 w-3" aria-hidden />
          </button>
        )}

        <button
          type="button"
          onClick={onToggle}
          className={cn(
            "flex h-7 w-5 items-center justify-center rounded-sm text-fg-subtle hover:text-fg",
            !hasChildren && "invisible",
          )}
          aria-label={expanded ? `Plegar «${node.title}»` : `Desplegar «${node.title}»`}
          tabIndex={hasChildren ? 0 : -1}
        >
          {expanded ? <ChevronDown className="h-3 w-3" aria-hidden /> : <ChevronRight className="h-3 w-3" aria-hidden />}
        </button>

        <div className="flex min-w-0 flex-1 items-center gap-2 py-1.5 pr-2">
          {renderLabel ? (
            renderLabel(node)
          ) : (
            <Link
              to="/procesos/$id"
              params={{ id: node.id }}
              className="flex min-w-0 items-center gap-2 rounded-sm group-hover:text-accent transition-colors"
            >
              <FileText className="h-3.5 w-3.5 shrink-0 text-fg-subtle group-hover:text-accent" aria-hidden />
              <span className="truncate text-sm">{node.title}</span>
            </Link>
          )}
          {node.version !== undefined && (
            <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle shrink-0">v{node.version}</span>
          )}
          {hasChildren && (
            <span className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle shrink-0" aria-label={`${node.children!.length} subprocesos`}>
              · {node.children!.length}
            </span>
          )}
          {node.tags && node.tags.length > 0 && (
            <span className="flex items-center gap-1.5 shrink-0">
              {node.tags.slice(0, 3).map((t) => (
                <span
                  key={t.id}
                  className="h-2.5 w-2.5 rounded-full ring-2 ring-bg shadow-sm"
                  style={{ backgroundColor: t.color }}
                  title={t.name}
                />
              ))}
            </span>
          )}
        </div>

        {canEdit && onCreateChild && (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            className="opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
            onClick={() => onCreateChild(node.id)}
            aria-label={`Crear subproceso de «${node.title}»`}
          >
            <Plus className="h-3 w-3" />
          </Button>
        )}
      </div>
    </li>
  )
}
