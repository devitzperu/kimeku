/**
 * Editor de flows sobre @xyflow/react 13. Cárgalo con `LazyFlowEditor` (./lazy.tsx).
 *
 * Cambios respecto a la v0.1 (xyflow 12):
 * - `onNodesChange`/`onEdgesChange` reciben un `NodeChangeset`/`EdgeChangeset`: se aplican con
 *   `changes.applyTo(nodes)` (ya no existen `applyNodeChanges`/`applyEdgeChanges`).
 * - El tema oscuro lo toma de la clase `.dark` del documento (`forceColorMode` solo para forzarlo).
 * - Tipos de nodo nuevos: start, end, set, condition (dos salidas), delay, http_request, human_task, note.
 */
import * as React from "react"
import {
  addEdge,
  Background,
  type Connection,
  Controls,
  type Edge,
  type EdgeChangeset,
  MiniMap,
  type NodeChangeset,
  ReactFlow,
  ReactFlowProvider,
  useReactFlow,
} from "@xyflow/react"
import "@xyflow/react/dist/style.css"
import { AlertTriangle, CheckCircle2, Loader2, Save } from "lucide-react"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { cn } from "@/lib/utils"
import {
  defaultData,
  type FlowGraph,
  type FlowNodeData,
  type FlowNodeType,
  newNodeId,
  NODE_TYPES,
  toFlowJson,
  validateFlow,
} from "./flow-model"
import { type FlowNode, NODE_META, nodeTypes } from "./flow-nodes"
import { NodePanel } from "./node-panel"

export interface FlowEditorProps {
  initialName?: string
  initial: FlowGraph
  canEdit: boolean
  /** Guarda el flujo. El JSON es compatible con xyflow (`{nodes, edges}`). */
  onSave?: (value: FlowGraph & { name: string }) => void | Promise<unknown>
  /** Se llama en cada cambio (útil para autoguardado o tests). */
  onChange?: (value: FlowGraph) => void
  /** Personas para asignar tareas humanas en el panel. */
  users?: { id: string; name: string }[]
  /** Contenido extra en la barra del editor (p. ej. selector de proceso). */
  toolbar?: React.ReactNode
  className?: string
}

const DND_MIME = "application/x-kimeku-node"

const textOf = (v: unknown, fallback: string) => (typeof v === "string" && v ? v : fallback)

export default function FlowEditor(props: FlowEditorProps) {
  return (
    <ReactFlowProvider>
      <FlowEditorInner {...props} />
    </ReactFlowProvider>
  )
}

function toEdges(graph: FlowGraph): Edge[] {
  return graph.edges.map((e) => ({ ...e }))
}

function FlowEditorInner({ initialName = "", initial, canEdit, onSave, onChange, users, toolbar, className }: FlowEditorProps) {
  const { screenToFlowPosition } = useReactFlow()
  const wrapperRef = React.useRef<HTMLDivElement>(null)
  const [name, setName] = React.useState(initialName)
  const [nodes, setNodes] = React.useState<FlowNode[]>(() => initial.nodes)
  const [edges, setEdges] = React.useState<Edge[]>(() => toEdges(initial))
  const [selectedId, setSelectedId] = React.useState<string | null>(null)
  const [dirty, setDirty] = React.useState(false)
  const [saving, setSaving] = React.useState(false)

  const graph = React.useMemo(() => toFlowJson(nodes, edges), [nodes, edges])
  const issues = React.useMemo(() => validateFlow(graph), [graph])
  const errors = issues.filter((i) => i.level === "error")

  const onChangeRef = React.useRef(onChange)
  React.useEffect(() => {
    onChangeRef.current = onChange
  }, [onChange])
  const firstRender = React.useRef(true)
  React.useEffect(() => {
    if (firstRender.current) {
      firstRender.current = false
      return
    }
    onChangeRef.current?.(graph)
  }, [graph])

  const onNodesChange = React.useCallback((changes: NodeChangeset<FlowNode>) => {
    setNodes((ns) => changes.applyTo(ns))
    if (changes.toArray().some((c) => c.type !== "select" && c.type !== "dimensions")) setDirty(true)
    for (const c of changes.getByType("remove")) setSelectedId((s) => (s === c.id ? null : s))
  }, [])

  const onEdgesChange = React.useCallback((changes: EdgeChangeset<Edge>) => {
    setEdges((es) => changes.applyTo(es))
    if (changes.toArray().some((c) => c.type !== "select")) setDirty(true)
  }, [])

  const onConnect = React.useCallback(
    (conn: Connection) => {
      const source = nodes.find((n) => n.id === conn.source)
      let label: string | undefined
      if (source?.type === "condition") {
        label = conn.sourceHandle === "false" ? textOf(source.data.falseLabel, "No") : textOf(source.data.trueLabel, "Sí")
      }
      setEdges((es) =>
        addEdge<Edge>(
          {
            ...conn,
            id: `e_${conn.source}_${conn.sourceHandle ?? "out"}_${conn.target}_${crypto.randomUUID().slice(0, 6)}`,
            label,
          },
          // Una salida de condición solo puede ir a un destino.
          source?.type === "condition" ? es.filter((e) => !(e.source === conn.source && e.sourceHandle === conn.sourceHandle)) : es,
        ),
      )
      setDirty(true)
    },
    [nodes],
  )

  const isValidConnection = React.useCallback(
    (c: Connection | Edge) => c.source !== c.target && !nodes.some((n) => n.id === c.target && (n.type === "start" || n.type === "note")),
    [nodes],
  )

  const addNode = (type: FlowNodeType, position?: { x: number; y: number }) => {
    if (type === "start" && nodes.some((n) => n.type === "start")) return
    const id = newNodeId(type)
    const pos =
      position ??
      (() => {
        const rect = wrapperRef.current?.getBoundingClientRect()
        const center = rect ? { x: rect.left + rect.width / 2, y: rect.top + rect.height / 2 } : { x: 300, y: 200 }
        const p = screenToFlowPosition(center)
        // Desplaza un poco cada nodo nuevo para que no queden apilados.
        const offset = (nodes.length % 5) * 24
        return { x: p.x - 90 + offset, y: p.y - 20 + offset }
      })()
    setNodes((ns) => [...ns.map((n) => ({ ...n, selected: false })), { id, type, position: pos, data: defaultData(type), selected: true }])
    setSelectedId(id)
    setDirty(true)
  }

  const patchNode = (id: string, patch: Partial<FlowNodeData>) => {
    setNodes((ns) => ns.map((n) => (n.id === id ? { ...n, data: { ...n.data, ...patch } } : n)))
    if (patch.trueLabel !== undefined || patch.falseLabel !== undefined) {
      setEdges((es) =>
        es.map((e) => {
          if (e.source !== id) return e
          if (e.sourceHandle === "true" && patch.trueLabel !== undefined) return { ...e, label: textOf(patch.trueLabel, "Sí") }
          if (e.sourceHandle === "false" && patch.falseLabel !== undefined) return { ...e, label: textOf(patch.falseLabel, "No") }
          return e
        }),
      )
    }
    setDirty(true)
  }

  const deleteNode = (id: string) => {
    setNodes((ns) => ns.filter((n) => n.id !== id))
    setEdges((es) => es.filter((e) => e.source !== id && e.target !== id))
    setSelectedId(null)
    setDirty(true)
  }

  const save = async () => {
    if (!onSave) return
    setSaving(true)
    try {
      await onSave({ ...graph, name: name.trim() })
      setDirty(false)
    } catch {
      // El llamador muestra el error (toast uniforme); seguimos con cambios sin guardar.
    } finally {
      setSaving(false)
    }
  }

  const selected = nodes.find((n) => n.id === selectedId) ?? null
  const hasStart = nodes.some((n) => n.type === "start")

  return (
    <div className={cn("grid grid-cols-1 gap-3 lg:grid-cols-[1fr_320px]", className)}>
      <div className="flex h-[640px] flex-col overflow-hidden rounded-lg border border-border bg-elevated">
        <div className="flex items-center gap-2 border-b border-border px-3 py-2">
          <Input
            value={name}
            onChange={(e) => {
              setName(e.target.value)
              setDirty(true)
            }}
            aria-label="Nombre del flujo"
            placeholder="Nombre del flujo"
            className="border-0 bg-transparent px-0 font-medium shadow-none focus-visible:ring-0"
            disabled={!canEdit}
            maxLength={200}
          />
          {toolbar}
          {dirty && (
            <output className="shrink-0 font-mono text-[10px] uppercase tracking-wider text-warning">
              ● cambios sin guardar
            </output>
          )}
          {canEdit && onSave && (
            <Button
              size="sm"
              onClick={() => void save()}
              disabled={saving || !dirty || errors.length > 0 || !name.trim()}
              title={errors.length ? "Corrige los errores antes de guardar" : undefined}
            >
              {saving ? <Loader2 className="h-3 w-3 animate-spin" /> : <Save className="h-3 w-3" />}
              Guardar
            </Button>
          )}
        </div>
        <div
          ref={wrapperRef}
          className="relative flex-1"
          onDragOver={(e) => {
            if (!canEdit) return
            e.preventDefault()
            e.dataTransfer.dropEffect = "move"
          }}
          onDrop={(e) => {
            if (!canEdit) return
            const type = e.dataTransfer.getData(DND_MIME)
            if (!(NODE_TYPES as readonly string[]).includes(type)) return
            e.preventDefault()
            addNode(type as FlowNodeType, screenToFlowPosition({ x: e.clientX - 90, y: e.clientY - 20 }))
          }}
        >
          <ReactFlow<FlowNode, Edge>
            nodes={nodes}
            edges={edges}
            nodeTypes={nodeTypes}
            onNodesChange={onNodesChange}
            onEdgesChange={onEdgesChange}
            onConnect={onConnect}
            isValidConnection={isValidConnection}
            onNodeClick={(_, n) => setSelectedId(n.id)}
            onPaneClick={() => setSelectedId(null)}
            nodesDraggable={canEdit}
            nodesConnectable={canEdit}
            elementsSelectable
            deleteKeyCode={canEdit ? ["Delete", "Backspace"] : null}
            fitView
            fitViewOptions={{ maxZoom: 1.2 }}
            proOptions={{ hideAttribution: true }}
            aria-label="Lienzo del flujo"
            ariaLabelConfig={{
              "node.a11yDescription.default": "Pulsa Enter o espacio para seleccionar el nodo. Usa las flechas para moverlo.",
              "node.a11yDescription.keyboardDisabled": "Pulsa Enter o espacio para seleccionar el nodo.",
              "node.a11yDescription.ariaLiveMessage": ({ direction, x, y }) => `Nodo movido hacia ${direction}, a x ${x}, y ${y}`,
              "edge.a11yDescription.default": "Pulsa Enter o espacio para seleccionar la conexión. Suprimir para eliminarla.",
              "controls.ariaLabel": "Controles del lienzo",
              "controls.zoomIn.ariaLabel": "Acercar",
              "controls.zoomOut.ariaLabel": "Alejar",
              "controls.fitView.ariaLabel": "Ajustar a la vista",
              "controls.interactive.ariaLabel": "Bloquear o desbloquear",
              "minimap.ariaLabel": "Minimapa",
              "handle.ariaLabel": "Conector",
            }}
          >
            <Background gap={24} size={1} color="var(--border)" />
            <Controls showInteractive={false} />
            <MiniMap pannable zoomable nodeColor={(n) => NODE_META[(n.type as FlowNodeType) ?? "note"]?.color ?? "var(--fg-subtle)"} />
          </ReactFlow>
        </div>
      </div>

      <aside className="space-y-3" aria-label="Panel del flujo">
        {canEdit && (
          <section className="space-y-2 rounded-lg border border-border bg-elevated p-3" aria-labelledby="flow-palette-title">
            <h3 id="flow-palette-title" className="font-mono text-[10px] uppercase tracking-widest text-fg-subtle">
              Paleta de nodos
            </h3>
            <p className="text-[11px] text-fg-muted">Haz clic para añadir o arrastra al lienzo.</p>
            <div className="grid grid-cols-2 gap-1.5">
              {NODE_TYPES.map((t) => {
                const meta = NODE_META[t]
                const disabled = t === "start" && hasStart
                return (
                  <Button
                    key={t}
                    type="button"
                    variant="outline"
                    size="sm"
                    draggable={!disabled}
                    onDragStart={(e) => {
                      e.dataTransfer.setData(DND_MIME, t)
                      e.dataTransfer.effectAllowed = "move"
                    }}
                    onClick={() => addNode(t)}
                    disabled={disabled}
                    title={disabled ? "Ya hay un nodo de inicio" : meta.hint}
                    className="justify-start gap-1.5"
                    data-node-type={t}
                  >
                    <meta.icon className="h-3 w-3" style={{ color: meta.color }} aria-hidden />
                    <span className="truncate text-[11px]">{meta.label}</span>
                  </Button>
                )
              })}
            </div>
          </section>
        )}

        {selected ? (
          <NodePanel
            key={selected.id}
            node={selected}
            canEdit={canEdit}
            onChange={(patch) => patchNode(selected.id, patch)}
            onDelete={() => deleteNode(selected.id)}
            onClose={() => setSelectedId(null)}
            users={users}
          />
        ) : (
          <div className="rounded-lg border border-dashed border-border bg-muted/30 p-4 text-center">
            <p className="mb-1 font-mono text-[10px] uppercase tracking-widest text-fg-subtle">Sin selección</p>
            <p className="text-xs text-fg-muted">Selecciona un nodo para editar su configuración.</p>
          </div>
        )}

        <section className="rounded-lg border border-border bg-elevated p-3" aria-labelledby="flow-issues-title" aria-live="polite">
          <h3 id="flow-issues-title" className="mb-2 font-mono text-[10px] uppercase tracking-widest text-fg-subtle">
            Validación
          </h3>
          {issues.length === 0 ? (
            <p className="flex items-center gap-1.5 text-xs text-success">
              <CheckCircle2 className="h-3.5 w-3.5" aria-hidden />
              El flujo está completo
            </p>
          ) : (
            <ul className="space-y-1">
              {issues.slice(0, 8).map((i, idx) => (
                <li key={idx}>
                  <button
                    type="button"
                    className={cn(
                      "flex w-full items-start gap-1.5 rounded-sm text-left text-xs hover:underline",
                      i.level === "error" ? "text-danger" : "text-warning",
                    )}
                    onClick={() => i.nodeId && setSelectedId(i.nodeId)}
                    disabled={!i.nodeId}
                  >
                    <AlertTriangle className="mt-0.5 h-3 w-3 shrink-0" aria-hidden />
                    <span>
                      <span className="sr-only">{i.level === "error" ? "Error: " : "Aviso: "}</span>
                      {i.message}
                    </span>
                  </button>
                </li>
              ))}
              {issues.length > 8 && <li className="text-xs text-fg-subtle">y {issues.length - 8} más…</li>}
            </ul>
          )}
        </section>
      </aside>
    </div>
  )
}
