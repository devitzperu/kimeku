/**
 * Rutas de actividades (todos), organización, configuración y portal de clientes.
 * Cada página se carga bajo demanda (chunk propio). El servidor vuelve a comprobar los
 * permisos en cada handler; las restricciones de rol aquí solo evitan pantallas inútiles.
 */
import { createRoute, lazyRouteComponent, redirect } from "@tanstack/react-router"
import { appRoute, portalRoute } from "@/router"

type AppRole = "ADMIN" | "EDITOR" | "VIEWER" | "CLIENT"

/** Definida aquí (no importada) para que no dependa del orden de evaluación de `router.tsx`. */
const adminOnly = ({ context }: { context: { me: { role: AppRole } } }) => {
  if (context.me.role !== "ADMIN") throw redirect({ to: "/" })
}

// ── Actividades ───────────────────────────────────────────────────────

export const todosRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/todos",
  component: lazyRouteComponent(() => import("@/pages/todos"), "TodosPage"),
})
export const todoRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/todos/$id",
  component: lazyRouteComponent(() => import("@/pages/todo-detail"), "TodoDetailPage"),
})

// ── Organización (ADMIN) ──────────────────────────────────────────────

export const areasRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/areas",
  beforeLoad: adminOnly,
  component: lazyRouteComponent(() => import("@/pages/areas"), "AreasPage"),
})
export const organigramaRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/organigrama",
  beforeLoad: adminOnly,
  component: lazyRouteComponent(() => import("@/pages/organigrama"), "OrganigramaPage"),
})
export const clientesRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/clientes",
  beforeLoad: adminOnly,
  component: lazyRouteComponent(() => import("@/pages/clientes"), "ClientesPage"),
})
export const clienteRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/clientes/$id",
  beforeLoad: adminOnly,
  component: lazyRouteComponent(() => import("@/pages/clientes"), "ClienteDetailPage"),
})

// ── Configuración ─────────────────────────────────────────────────────

export const perfilRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/configuracion/perfil",
  component: lazyRouteComponent(() => import("@/pages/config/perfil"), "PerfilPage"),
})
export const tagsRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/configuracion/tags",
  component: lazyRouteComponent(() => import("@/pages/tags"), "TagsPage"),
})
export const usuariosRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/configuracion/usuarios",
  beforeLoad: adminOnly,
  component: lazyRouteComponent(() => import("@/pages/config/usuarios"), "UsuariosPage"),
})
export const invitacionesRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/configuracion/invitaciones",
  beforeLoad: adminOnly,
  component: lazyRouteComponent(() => import("@/pages/config/invitaciones"), "InvitacionesPage"),
})
/** Cualquier usuario interno puede tener API keys (los scopes se limitan por rol). */
export const apiKeysRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/configuracion/api-keys",
  component: lazyRouteComponent(() => import("@/pages/config/api-keys"), "ApiKeysPage"),
})
export const integracionesRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/configuracion/integraciones",
  component: lazyRouteComponent(() => import("@/pages/config/integraciones"), "IntegracionesPage"),
})
export const auditoriaRoute = createRoute({
  getParentRoute: () => appRoute,
  path: "/configuracion/auditoria",
  beforeLoad: adminOnly,
  component: lazyRouteComponent(() => import("@/pages/config/auditoria"), "AuditoriaPage"),
})

export const adminAppRoutes = [
  todosRoute,
  todoRoute,
  areasRoute,
  organigramaRoute,
  clientesRoute,
  clienteRoute,
  perfilRoute,
  tagsRoute,
  usuariosRoute,
  invitacionesRoute,
  apiKeysRoute,
  integracionesRoute,
  auditoriaRoute,
] as const

// ── Portal de clientes (CLIENT) ───────────────────────────────────────

export const portalIndexRoute = createRoute({
  getParentRoute: () => portalRoute,
  path: "/",
  component: lazyRouteComponent(() => import("@/pages/portal-home"), "PortalHome"),
})
export const portalProcessRoute = createRoute({
  getParentRoute: () => portalRoute,
  path: "/procesos/$id",
  component: lazyRouteComponent(() => import("@/pages/portal-home"), "PortalProcessPage"),
})

export const portalRoutes = [portalIndexRoute, portalProcessRoute] as const
