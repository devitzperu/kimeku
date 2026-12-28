import { Outlet, useRouteContext } from "@tanstack/react-router"
import { Inbox } from "lucide-react"
import { EmptyState } from "@/components/layout/empty-state"
import { PageHeader } from "@/components/layout/page-header"
import { UserMenu } from "@/components/layout/user-menu"
import { Brand } from "@/components/layout/brand"
import { ThemeToggle } from "@/components/theme-toggle"

/** Portal de clientes (rol CLIENT): diseño mínimo, sin la navegación interna. */
export function PortalLayout() {
  const { me } = useRouteContext({ from: "/portal" })
  return (
    <div className="flex min-h-screen flex-col bg-bg">
      <header className="sticky top-0 z-30 flex h-14 items-center gap-3 border-b border-border bg-bg/80 px-4 backdrop-blur md:px-8">
        <Brand />
        <span className="hidden font-mono text-[10px] uppercase tracking-widest text-fg-subtle sm:inline">· Portal de clientes</span>
        <div className="ml-auto flex items-center gap-1.5">
          <ThemeToggle />
          <UserMenu me={me} showProfile={false} />
        </div>
      </header>
      <main id="contenido" className="flex-1 px-4 py-6 md:px-8 md:py-10">
        <div className="mx-auto w-full max-w-6xl">
          <Outlet />
        </div>
      </main>
    </div>
  )
}

export function PortalHome() {
  return (
    <div className="space-y-8 animate-fade-in">
      <PageHeader ribbon="Portal" title="Tus solicitudes" description="Aquí verás el avance de las actividades compartidas contigo." />
      <EmptyState
        icon={<Inbox className="h-5 w-5" />}
        title="Nada por aquí todavía"
        description="Cuando el equipo comparta actividades contigo, aparecerán en esta lista y se actualizarán en tiempo real."
      />
    </div>
  )
}
