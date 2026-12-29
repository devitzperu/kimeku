import * as React from "react"
import { Outlet, useNavigate, useRouteContext } from "@tanstack/react-router"
import { toast } from "sonner"
import { Header } from "@/components/layout/header"
import { Sidebar } from "@/components/layout/sidebar"
import { onServiceWorkerMessage, playSound } from "@/lib/sw"

/** Contenedor del panel interno (ADMIN, EDITOR, VIEWER). */
export function AppLayout() {
  const { me } = useRouteContext({ from: "/_app" })
  const navigate = useNavigate()

  // Alarmas de actividades que llegan por push mientras la app está abierta.
  React.useEffect(
    () =>
      onServiceWorkerMessage((msg) => {
        playSound("bell")
        toast(msg.title, {
          description: msg.body,
          action: msg.todoId
            ? { label: "Abrir", onClick: () => void navigate({ to: "/todos/$id", params: { id: msg.todoId as string } }) }
            : undefined,
        })
      }),
    [navigate],
  )

  return (
    <div className="flex min-h-screen bg-bg">
      <a
        href="#contenido"
        className="sr-only focus:not-sr-only focus:fixed focus:left-4 focus:top-3 focus:z-50 focus:rounded-md focus:bg-elevated focus:px-3 focus:py-2 focus:text-sm focus:shadow-md"
      >
        Saltar al contenido
      </a>
      <Sidebar role={me.role} />
      <div className="flex min-w-0 flex-1 flex-col">
        <Header me={me} />
        <main id="contenido" tabIndex={-1} className="flex-1 px-4 py-6 outline-none md:px-8 md:py-10">
          <div className="mx-auto max-w-7xl">
            <Outlet />
          </div>
        </main>
      </div>
    </div>
  )
}
