import type { QueryClient } from "@tanstack/react-query"
import {
  createRootRouteWithContext,
  createRoute,
  createRouter,
  Outlet,
  redirect,
} from "@tanstack/react-router"
import { fetchMe, homeForRole, meQueryKey } from "@/api/auth"
import type { Me } from "@/api/client"
import { AppLayout } from "@/pages/app-layout"
import { InvitePage } from "@/pages/invite"
import { LoginPage } from "@/pages/login"
import { ErrorPage, NotFoundPage } from "@/pages/not-found"
import { PortalLayout } from "@/pages/portal"
import { adminAppRoutes, portalRoutes } from "@/routes/admin"
import { createWorkRoutes } from "@/routes/work"

export type RouterContext = { queryClient: QueryClient }

async function loadMe(qc: QueryClient): Promise<Me | null> {
  return qc.ensureQueryData({ queryKey: meQueryKey, queryFn: fetchMe, staleTime: 5 * 60_000 })
}

const rootRoute = createRootRouteWithContext<RouterContext>()({
  component: Outlet,
  notFoundComponent: NotFoundPage,
  errorComponent: ({ error, reset }) => <ErrorPage error={error} reset={reset} />,
})

// ── Público ────────────────────────────────────────────────────────────

const loginRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/login",
  validateSearch: (search: Record<string, unknown>): { next?: string } => ({
    next: typeof search.next === "string" && search.next.length <= 2000 ? search.next : undefined,
  }),
  beforeLoad: async ({ context }) => {
    const me = await loadMe(context.queryClient).catch(() => null)
    if (me) throw redirect({ to: homeForRole(me.role) })
  },
  component: LoginPage,
})

const inviteRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/invite/$token",
  component: InvitePage,
})

// ── Panel interno (ADMIN, EDITOR, VIEWER) ─────────────────────────────

export const appRoute = createRoute({
  getParentRoute: () => rootRoute,
  id: "_app",
  beforeLoad: async ({ context, location }) => {
    const me = await loadMe(context.queryClient)
    if (!me) throw redirect({ to: "/login", search: { next: location.href } })
    if (me.role === "CLIENT") throw redirect({ to: "/portal" })
    return { me }
  },
  component: AppLayout,
})
export type AppRoute = typeof appRoute

// Inicio, procesos, flujos, bitácora e historial: ver `routes/work.tsx`.
// Actividades, organización y configuración: ver `routes/admin.tsx`.

// ── Portal de clientes (CLIENT) ───────────────────────────────────────

export const portalRoute = createRoute({
  getParentRoute: () => rootRoute,
  path: "/portal",
  beforeLoad: async ({ context, location }) => {
    const me = await loadMe(context.queryClient)
    if (!me) throw redirect({ to: "/login", search: { next: location.href } })
    if (me.role !== "CLIENT") throw redirect({ to: "/" })
    return { me }
  },
  component: PortalLayout,
})

export const routeTree = rootRoute.addChildren([
  loginRoute,
  inviteRoute,
  appRoute.addChildren([
    ...createWorkRoutes(appRoute),
    ...adminAppRoutes,
  ]),
  portalRoute.addChildren([...portalRoutes]),
])

export function createAppRouter(queryClient: QueryClient) {
  return createRouter({
    routeTree,
    context: { queryClient },
    defaultPreload: "intent",
    defaultPreloadStaleTime: 0,
    scrollRestoration: true,
    defaultPendingMs: 300,
  })
}

declare module "@tanstack/react-router" {
  interface Register {
    router: ReturnType<typeof createAppRouter>
  }
}
