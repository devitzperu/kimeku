/**
 * Rutas de trabajo diario: inicio, procesos, flujos, bitácora e historial.
 * Las páginas pesadas se cargan bajo demanda (`lazyRouteComponent`) para mantener el bundle partido.
 */
import { createRoute, lazyRouteComponent } from "@tanstack/react-router"
import type { Schemas } from "@/api/client"
import type { AppRoute } from "@/router"

/** Búsqueda opcional de los formularios "nuevo" (p. ej. `?parentId=` o `?processId=`). */
const optionalString = (v: unknown) => (typeof v === "string" && v.length > 0 && v.length <= 200 ? v : undefined)

type HistorialStatus = Schemas["HistorialStatus"]
const HISTORIAL_STATUSES: readonly string[] = ["PENDING", "IN_PROGRESS", "COMPLETED", "CANCELLED"] satisfies HistorialStatus[]
/** Estado de historial válido en la búsqueda (otro valor se ignora). */
const historialStatus = (v: unknown) => (typeof v === "string" && HISTORIAL_STATUSES.includes(v) ? (v as HistorialStatus) : undefined)

export function createWorkRoutes(appRoute: AppRoute) {
  const inicio = createRoute({
    getParentRoute: () => appRoute,
    path: "/",
    component: lazyRouteComponent(() => import("@/pages/work/inicio"), "InicioPage"),
  })

  // ── Procesos ──
  const procesos = createRoute({
    getParentRoute: () => appRoute,
    path: "/procesos",
    validateSearch: (s: Record<string, unknown>): { q?: string } => ({ q: optionalString(s.q) }),
    component: lazyRouteComponent(() => import("@/pages/work/procesos-list"), "ProcesosPage"),
  })
  const proceso = createRoute({
    getParentRoute: () => appRoute,
    path: "/procesos/$id",
    validateSearch: (s: Record<string, unknown>): { tab?: string } => ({ tab: optionalString(s.tab) }),
    component: lazyRouteComponent(() => import("@/pages/work/proceso-detail"), "ProcesoPage"),
  })

  // ── Flujos ──
  const flows = createRoute({
    getParentRoute: () => appRoute,
    path: "/flows",
    validateSearch: (s: Record<string, unknown>): { processId?: string } => ({ processId: optionalString(s.processId) }),
    component: lazyRouteComponent(() => import("@/pages/flows-list"), "FlowsListPage"),
  })
  const flowExecutions = createRoute({
    getParentRoute: () => appRoute,
    path: "/flows/ejecuciones",
    validateSearch: (s: Record<string, unknown>): { status?: string; flowId?: string; processId?: string } => ({
      status: optionalString(s.status),
      flowId: optionalString(s.flowId),
      processId: optionalString(s.processId),
    }),
    component: lazyRouteComponent(() => import("@/pages/work/flows-executions"), "FlowsExecutionsPage"),
  })
  const flowNew = createRoute({
    getParentRoute: () => appRoute,
    path: "/flows/nuevo",
    validateSearch: (s: Record<string, unknown>): { processId?: string } => ({ processId: optionalString(s.processId) }),
    component: lazyRouteComponent(() => import("@/pages/flow-editor-page"), "FlowNewPage"),
  })
  const flow = createRoute({
    getParentRoute: () => appRoute,
    path: "/flows/$id",
    validateSearch: (s: Record<string, unknown>): { tab?: string } => ({ tab: optionalString(s.tab) }),
    component: lazyRouteComponent(() => import("@/pages/flow-editor-page"), "FlowEditorPage"),
  })
  const flowExecution = createRoute({
    getParentRoute: () => appRoute,
    path: "/flows/$id/ejecuciones/$executionId",
    component: lazyRouteComponent(() => import("@/pages/work/flow-execution"), "FlowExecutionPage"),
  })

  // ── Bitácora ──
  const bitacora = createRoute({
    getParentRoute: () => appRoute,
    path: "/bitacora",
    validateSearch: (s: Record<string, unknown>): { processId?: string; authorId?: string } => ({
      processId: optionalString(s.processId),
      authorId: optionalString(s.authorId),
    }),
    component: lazyRouteComponent(() => import("@/pages/work/bitacora-list"), "BitacoraListPage"),
  })
  const bitacoraNew = createRoute({
    getParentRoute: () => appRoute,
    path: "/bitacora/nueva",
    validateSearch: (s: Record<string, unknown>): { processId?: string } => ({ processId: optionalString(s.processId) }),
    component: lazyRouteComponent(() => import("@/pages/work/bitacora-detail"), "BitacoraNewPage"),
  })
  const bitacoraItem = createRoute({
    getParentRoute: () => appRoute,
    path: "/bitacora/$id",
    component: lazyRouteComponent(() => import("@/pages/work/bitacora-detail"), "BitacoraPage"),
  })

  // ── Historial ──
  const historial = createRoute({
    getParentRoute: () => appRoute,
    path: "/historial",
    validateSearch: (s: Record<string, unknown>): { processId?: string; status?: HistorialStatus; ownerId?: string } => ({
      processId: optionalString(s.processId),
      status: historialStatus(s.status),
      ownerId: optionalString(s.ownerId),
    }),
    component: lazyRouteComponent(() => import("@/pages/work/historial-list"), "HistorialListPage"),
  })
  const historialItem = createRoute({
    getParentRoute: () => appRoute,
    path: "/historial/$id",
    component: lazyRouteComponent(() => import("@/pages/work/historial-detail"), "HistorialPage"),
  })

  return [
    inicio,
    procesos,
    proceso,
    flows,
    flowExecutions,
    flowNew,
    flow,
    flowExecution,
    bitacora,
    bitacoraNew,
    bitacoraItem,
    historial,
    historialItem,
  ] as const
}
