import { Link } from "@tanstack/react-router"
import { Plus } from "lucide-react"
import { Button } from "@/components/ui/button"
import { SectionPage } from "./section"
import { SECTIONS } from "./sections"

export function FlowsListPage() {
  return (
    <SectionPage
      def={SECTIONS.flows}
      actions={
        <Button asChild size="sm">
          <Link to="/flows/nuevo">
            <Plus className="h-3.5 w-3.5" aria-hidden />
            Nuevo flujo
          </Link>
        </Button>
      }
    />
  )
}
