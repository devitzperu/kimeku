import { Link, type LinkProps, useParams } from "@tanstack/react-router"
import { ArrowLeft } from "lucide-react"
import { Button } from "@/components/ui/button"
import type { SectionDef } from "./section"
import { SectionPage } from "./section"

/** Detalle genérico (ola 1). `backTo` es la lista de la sección. */
export function DetailPlaceholder({ def, backTo, backLabel }: { def: SectionDef; backTo: NonNullable<LinkProps["to"]>; backLabel: string }) {
  const { id } = useParams({ strict: false })
  return (
    <div className="space-y-4">
      <Button asChild variant="ghost" size="sm" className="-ml-3">
        <Link to={backTo}>
          <ArrowLeft className="h-3.5 w-3.5" aria-hidden />
          <span className="font-mono text-[11px] uppercase tracking-wider">{backLabel}</span>
        </Link>
      </Button>
      <SectionPage def={{ ...def, ribbon: `${def.ribbon} · ${id ?? ""}` }} />
    </div>
  )
}
