import { StrictMode } from "react"
import { createRoot } from "react-dom/client"
import { QueryClientProvider } from "@tanstack/react-query"
import { RouterProvider } from "@tanstack/react-router"
import { meQueryKey } from "@/api/auth"
import { setUnauthorizedHandler } from "@/api/client"
import { createQueryClient } from "@/api/query"
import { Toaster } from "@/components/ui/sonner"
import { ThemeProvider } from "@/lib/theme"
import { registerServiceWorker } from "@/lib/sw"
import { createAppRouter } from "@/router"
import "@/styles/globals.css"

const queryClient = createQueryClient()
const router = createAppRouter(queryClient)

// 401 en cualquier llamada: sesión caducada → login (navegación SPA, conservando la ruta).
setUnauthorizedHandler(() => {
  const { pathname, href } = router.state.location
  if (pathname === "/login" || pathname.startsWith("/invite/")) return
  queryClient.setQueryData(meQueryKey, null)
  void router.navigate({ to: "/login", search: { next: href }, replace: true })
})

registerServiceWorker()

const root = document.getElementById("root")
if (!root) throw new Error("Falta #root en index.html")

createRoot(root).render(
  <StrictMode>
    <ThemeProvider>
      <QueryClientProvider client={queryClient}>
        <RouterProvider router={router} />
        <Toaster position="bottom-right" />
      </QueryClientProvider>
    </ThemeProvider>
  </StrictMode>,
)
