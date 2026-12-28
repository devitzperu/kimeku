import { Link, useParams } from "@tanstack/react-router"
import { ArrowLeft } from "lucide-react"
import { toast } from "sonner"
import type { FlowGraph } from "@/components/flows/flow-model"
import { LazyFlowEditor } from "@/components/flows/lazy"
import { PageHeader } from "@/components/layout/page-header"
import { Button } from "@/components/ui/button"

/** Grafo inicial de un flujo nuevo. */
export const STARTER_FLOW: FlowGraph = {
  nodes: [
    { id: "start_1", type: "start", position: { x: 0, y: 80 }, data: { label: "Inicio", trigger: "manual" } },
    { id: "end_1", type: "end", position: { x: 420, y: 80 }, data: { label: "Fin" } },
  ],
  edges: [{ id: "e_start_1_end_1", source: "start_1", target: "end_1" }],
}

/**
 * Ola 1: el editor funciona en memoria; guardar todavía no llama a la API
 * (en la ola 2: `PUT /api/flows/{id}` con `{name, nodes, edges}`).
 */
export function FlowEditorPage() {
  const params = useParams({ strict: false })
  const isNew = !params.id
  return (
    <div className="space-y-6 animate-fade-in">
      <Button asChild variant="ghost" size="sm" className="-ml-3">
        <Link to="/flows">
          <ArrowLeft className="h-3.5 w-3.5" aria-hidden />
          <span className="font-mono text-[11px] uppercase tracking-wider">Flujos</span>
        </Link>
      </Button>
      <PageHeader
        ribbon={isNew ? "Nuevo flujo" : `Flujo · ${params.id}`}
        title={isNew ? "Diseña un flujo" : "Editar flujo"}
        description="Arrastra nodos desde la paleta, conéctalos y configura cada uno en el panel lateral."
      />
      <LazyFlowEditor
        initialName={isNew ? "Nuevo flujo" : ""}
        initial={STARTER_FLOW}
        canEdit
        onSave={() => {
          toast.info("El guardado se conectará con la API en la siguiente etapa")
        }}
      />
    </div>
  )
}
