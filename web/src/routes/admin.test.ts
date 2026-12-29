import { QueryClient } from "@tanstack/react-query"
import { describe, expect, it } from "vitest"
import { createAppRouter } from "@/router"

describe("rutas de admin.tsx", () => {
  it("se registran en el árbol (sin problemas de orden de importación)", () => {
    const router = createAppRouter(new QueryClient())
    const paths = Object.keys(router.routesByPath)
    for (const p of [
      "/todos",
      "/todos/$id",
      "/areas",
      "/organigrama",
      "/clientes/$id",
      "/configuracion/perfil",
      "/configuracion/tags",
      "/configuracion/usuarios",
      "/configuracion/invitaciones",
      "/configuracion/api-keys",
      "/configuracion/integraciones",
      "/configuracion/auditoria",
      "/portal",
      "/portal/procesos/$id",
    ]) {
      expect(paths).toContain(p)
    }
  })
})
