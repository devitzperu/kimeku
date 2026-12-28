import type { LucideIcon } from "lucide-react"
import { Construction } from "lucide-react"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"

export type SectionDef = {
  ribbon: string
  title: string
  description: string
  icon: LucideIcon
  emptyTitle: string
  emptyDescription: string
}

/** Página de sección (ola 1: cabecera + estado vacío; los datos se conectan en la ola 2). */
export function SectionPage({ def, actions, children }: { def: SectionDef; actions?: React.ReactNode; children?: React.ReactNode }) {
  const Icon = def.icon
  return (
    <div className="space-y-8 animate-fade-in">
      <PageHeader ribbon={def.ribbon} title={def.title} description={def.description} actions={actions} />
      {children ?? (
        <EmptyState
          icon={<Icon className="h-5 w-5" />}
          title={def.emptyTitle}
          description={def.emptyDescription}
          action={
            <span className="inline-flex items-center gap-1.5 font-mono text-[10px] uppercase tracking-widest text-fg-subtle">
              <Construction className="h-3 w-3" aria-hidden />
              Pendiente de conectar con la API
            </span>
          }
        />
      )}
    </div>
  )
}
