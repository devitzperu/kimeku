import { Link } from "@tanstack/react-router"
import { Compass } from "lucide-react"
import { EmptyState } from "@/components/layout/empty-state"
import { Button } from "@/components/ui/button"

export function NotFoundPage() {
  return (
    <div className="mx-auto max-w-xl py-16">
      <EmptyState
        icon={<Compass className="h-5 w-5" />}
        title="Página no encontrada"
        description="La dirección no existe o no tienes acceso a ella."
        action={
          <Button asChild variant="outline" size="sm">
            <Link to="/">Volver al inicio</Link>
          </Button>
        }
      />
    </div>
  )
}

export function ErrorPage({ error, reset }: { error: unknown; reset?: () => void }) {
  return (
    <div className="mx-auto max-w-xl py-16">
      <EmptyState
        title="Algo salió mal"
        description={error instanceof Error ? error.message : "Error inesperado"}
        action={
          reset ? (
            <Button variant="outline" size="sm" onClick={reset}>
              Reintentar
            </Button>
          ) : undefined
        }
      />
    </div>
  )
}
