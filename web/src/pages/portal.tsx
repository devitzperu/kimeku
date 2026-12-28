import { Link, Outlet, useRouteContext } from "@tanstack/react-router"
import { Brand } from "@/components/layout/brand"
import { UserMenu } from "@/components/layout/user-menu"
import { ThemeToggle } from "@/components/theme-toggle"

/** Portal de clientes (rol CLIENT): diseño mínimo, sin la navegación interna. */
export function PortalLayout() {
  const { me } = useRouteContext({ from: "/portal" })
  return (
    <div className="flex min-h-screen flex-col bg-bg">
      <header className="sticky top-0 z-30 flex h-14 items-center gap-3 border-b border-border bg-bg/80 px-4 backdrop-blur md:px-8">
        <Link to="/portal" aria-label="Inicio del portal">
          <Brand />
        </Link>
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
