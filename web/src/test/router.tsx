/** Utilidad de test: renderiza una página dentro de un router en memoria (TanStack Router). */
import * as React from "react"
import { createMemoryHistory, createRootRoute, createRoute, createRouter, Outlet, RouterProvider, useLocation } from "@tanstack/react-router"
import { render } from "@testing-library/react"
import { withQuery } from "./api-mock"

// jsdom no implementa `scrollTo` (lo usa la restauración de scroll del router).
window.scrollTo = () => {}

/** Página de cualquier otra ruta: muestra la ruta, para comprobar navegaciones. */
function Elsewhere() {
  const loc = useLocation()
  return <p data-testid="elsewhere">{loc.pathname}</p>
}

/**
 * Monta `component` en la ruta `path` (bajo el layout `_app`, como en la app, para que
 * `useParams({ from: "/_app/..." })` funcione) y navega a `url`.
 */
export function renderRoute(path: string, component: () => React.ReactNode, url: string) {
  const root = createRootRoute({ component: Outlet })
  const app = createRoute({ getParentRoute: () => root, id: "_app", component: Outlet })
  const page = createRoute({ getParentRoute: () => app, path, component })
  const other = createRoute({ getParentRoute: () => app, path: "$", component: Elsewhere })
  const router = createRouter({
    routeTree: root.addChildren([app.addChildren([page, other])]),
    history: createMemoryHistory({ initialEntries: [url] }),
  })
  return render(withQuery(<RouterProvider router={router as never} />))
}
