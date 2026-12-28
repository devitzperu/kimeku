import type { QueryClient } from "@tanstack/react-query"
import {
  createRootRouteWithContext,
  createRoute,
  createRouter,
  lazyRouteComponent,
  Outlet,
  redirect,
} from "@tanstack/react-router"
import { fetchMe, homeForRole, meQueryKey } from "@/api/auth"
import type { Me } from "@/api/client"
import { AppLayout } from "@/pages/app-layout"
import { DetailPlaceholder } from "@/pages/detail"
import { InvitePage } from "@/pages/invite"
import { LoginPage } from "@/pages/login"
import { ErrorPage, NotFoundPage } from "@/pages/not-found"
import { PortalHome, PortalLayout } from "@/pages/portal"
import { SectionPage } from "@/pages/section"
import { SECTIONS } from "@/pages/sections"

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

const appRoute = createRoute({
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

/** Restringe una ruta a ciertos roles (el servidor vuelve a comprobarlo en cada handler). */
const requireRole =
  (...roles: Me["role"][]) =>
  ({ context }: { context: { me: Me } }) => {
    if (!roles.includes(context.me.role)) throw redirect({ to: "/" })
  }

const page = <const P extends string>(path: P, def: (typeof SECTIONS)[keyof typeof SECTIONS], opts: { admin?: boolean } = {}) =>
  createRoute({
    getParentRoute: () => appRoute,
    path,
    beforeLoad: opts.admin ? requireRole("ADMIN") : undefined,
    component: () => <SectionPage def={def} />,
  })

const indexRoute = page("/", SECTIONS.inicio)
const procesosRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/procesos",
  component: () => <SectionPage def={SECTIONS.procesos} />,
})
const procesoRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/procesos/$id",
  component: () => <DetailPlaceholder def={SECTIONS.procesos} backTo="/procesos" backLabel="Procesos" />,
})
const bitacoraRoute = page("/bitacora", SECTIONS.bitacora)
const bitacoraItemRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/bitacora/$id",
  component: () => <DetailPlaceholder def={SECTIONS.bitacora} backTo="/bitacora" backLabel="Bitácora" />,
})
const historialRoute = page("/historial", SECTIONS.historial)
const historialItemRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/historial/$id",
  component: () => <DetailPlaceholder def={SECTIONS.historial} backTo="/historial" backLabel="Historial" />,
})
const flowsRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/flows",
  component: lazyRouteComponent(() => import("@/pages/flows-list"), "FlowsListPage"),
})
const flowNewRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/flows/nuevo",
  component: lazyRouteComponent(() => import("@/pages/flow-editor-page"), "FlowEditorPage"),
})
const flowRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/flows/$id",
  component: lazyRouteComponent(() => import("@/pages/flow-editor-page"), "FlowEditorPage"),
})
const todosRoute = page("/todos", SECTIONS.todos)
const todoRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/todos/$id",
  component: () => <DetailPlaceholder def={SECTIONS.todo} backTo="/todos" backLabel="Actividades" />,
})
const areasRoute = page("/areas", SECTIONS.areas, { admin: true })
const organigramaRoute = page("/organigrama", SECTIONS.organigrama, { admin: true })
const clientesRoute = page("/clientes", SECTIONS.clientes, { admin: true })
const clienteRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/clientes/$id",
  beforeLoad: requireRole("ADMIN"),
  component: () => <DetailPlaceholder def={SECTIONS.clientes} backTo="/clientes" backLabel="Clientes" />,
})
const perfilRoute = page("/configuracion/perfil", SECTIONS.perfil)
const tagsRoute = page("/configuracion/tags", SECTIONS.tags)
const usuariosRoute = page("/configuracion/usuarios", SECTIONS.usuarios, { admin: true })
const apiKeysRoute = page("/configuracion/api-keys", SECTIONS.apiKeys, { admin: true })
const integracionesRoute = page("/configuracion/integraciones", SECTIONS.integraciones, { admin: true })

// ── Portal de clientes (CLIENT) ───────────────────────────────────────

const portalRoute = createRoute({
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
const portalIndexRoute = createRoute({ getParentRoute: () => portalRoute, path: "/", component: PortalHome })

export const routeTree = rootRoute.addChildren([
  loginRoute,
  inviteRoute,
  appRoute.addChildren([
    indexRoute,
    procesosRoute,
    procesoRoute,
    bitacoraRoute,
    bitacoraItemRoute,
    historialRoute,
    historialItemRoute,
    flowsRoute,
    flowNewRoute,
    flowRoute,
    todosRoute,
    todoRoute,
    areasRoute,
    organigramaRoute,
    clientesRoute,
    clienteRoute,
    perfilRoute,
    tagsRoute,
    usuariosRoute,
    apiKeysRoute,
    integracionesRoute,
  ]),
  portalRoute.addChildren([portalIndexRoute]),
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
