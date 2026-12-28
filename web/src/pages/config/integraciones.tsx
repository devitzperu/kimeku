import * as React from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { useNavigate } from "@tanstack/react-router"
import { ExternalLink, GitBranch, Plug, Unplug } from "lucide-react"
import { toast } from "sonner"
import { api, type Schemas, unwrap } from "@/api/client"
import { qk, useSession } from "@/components/admin/catalog"
import { ConfirmDialog } from "@/components/admin/confirm-dialog"
import { QueryState } from "@/components/admin/query-state"
import { PageHeader } from "@/components/layout/page-header"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { Card, CardContent, CardDescription, CardFooter, CardHeader, CardTitle } from "@/components/ui/card"
import { formatDateTime } from "@/lib/utils"

type Integration = Schemas["IntegrationStatus"]

const PROVIDER = {
  github: { name: "GitHub", description: "Vincula repositorios de GitHub a tus procesos." },
  gitlab: { name: "GitLab", description: "Vincula proyectos de GitLab a tus procesos." },
} as const

/** Códigos de `?error=` que devuelve el callback OAuth del servidor. */
export const INTEGRATION_ERRORS: Record<string, string> = {
  provider_denied: "Cancelaste la autorización en el proveedor.",
  missing_params: "La respuesta del proveedor llegó incompleta. Intenta de nuevo.",
  invalid_state: "La solicitud caducó o no es válida. Vuelve a conectar desde aquí.",
  token_exchange: "No se pudo obtener el acceso del proveedor. Intenta de nuevo.",
  not_configured: "La integración no está configurada en el servidor.",
  account_in_use: "Esa cuenta ya está vinculada a otro usuario de Kimeku.",
}

export function IntegracionesPage() {
  const me = useSession()
  const canLink = me?.role === "ADMIN" || me?.role === "EDITOR"
  const qc = useQueryClient()
  const navigate = useNavigate()
  const status = useQuery({ queryKey: qk.integrations, queryFn: () => unwrap(api.GET("/api/integrations")) })
  const [disconnecting, setDisconnecting] = React.useState<Integration | null>(null)
  const disconnect = useMutation({
    mutationFn: (provider: Integration["provider"]) => unwrap(api.DELETE("/api/integrations/{provider}", { params: { path: { provider } } })),
    meta: { silentError: true },
    onSuccess: () => {
      void qc.invalidateQueries({ queryKey: qk.integrations })
      toast.success("Integración desconectada")
    },
  })

  // Resultado del flujo OAuth (?connected=github | ?error=código): aviso y limpiar la URL.
  React.useEffect(() => {
    const params = new URLSearchParams(window.location.search)
    const connected = params.get("connected")
    const error = params.get("error")
    if (!connected && !error) return
    if (connected) toast.success(`${PROVIDER[connected as keyof typeof PROVIDER]?.name ?? connected} conectado`)
    if (error) toast.error(INTEGRATION_ERRORS[error] ?? "No se pudo completar la conexión")
    void navigate({ to: "/configuracion/integraciones", replace: true })
  }, [navigate])

  return (
    <div className="space-y-6 animate-fade-in">
      <PageHeader
        ribbon="H · Configuración"
        title="Integraciones"
        description="GitHub y GitLab: vincula código a los procesos para que la documentación no se aleje de lo que se ejecuta."
      />
      <QueryState
        query={status}
        isEmpty={(d) => d.length === 0}
        empty={{ icon: <Plug className="h-5 w-5" />, title: "Sin integraciones disponibles" }}
      >
        {(items) => (
          <div className="grid gap-4 md:grid-cols-2">
            {items.map((it) => {
              const meta = PROVIDER[it.provider]
              return (
                <Card key={it.provider}>
                  <CardHeader>
                    <CardTitle className="flex items-center gap-2">
                      <GitBranch className="h-4 w-4" aria-hidden />
                      {meta.name}
                      {it.connected ? (
                        <Badge variant="success">Conectado</Badge>
                      ) : it.configured ? (
                        <Badge variant="outline">Sin conectar</Badge>
                      ) : (
                        <Badge variant="warning">No configurado</Badge>
                      )}
                    </CardTitle>
                    <CardDescription>{meta.description}</CardDescription>
                  </CardHeader>
                  <CardContent className="space-y-1 text-xs text-fg-muted">
                    {it.connected ? (
                      <>
                        {it.providerAccountId && <p>Cuenta: <span className="font-mono">{it.providerAccountId}</span></p>}
                        <p>Conectado: {formatDateTime(it.connectedAt)}</p>
                        {it.expiresAt && <p>El acceso caduca: {formatDateTime(it.expiresAt)}</p>}
                        {it.scope && <p>Permisos: <span className="font-mono">{it.scope}</span></p>}
                      </>
                    ) : it.configured ? (
                      <p>Conecta tu cuenta para vincular repositorios a los procesos.</p>
                    ) : (
                      <p>Quien administra el servidor debe configurar la aplicación OAuth de {meta.name}.</p>
                    )}
                  </CardContent>
                  {canLink && it.configured && (
                    <CardFooter className="gap-2">
                      {it.connected ? (
                        <Button variant="outline" onClick={() => setDisconnecting(it)}>
                          <Unplug aria-hidden /> Desconectar
                        </Button>
                      ) : (
                        // Navegación completa: el servidor redirige al proveedor (OAuth).
                        <Button asChild>
                          <a href={`/api/integrations/${it.provider}/connect`}>
                            <ExternalLink aria-hidden /> Conectar {meta.name}
                          </a>
                        </Button>
                      )}
                    </CardFooter>
                  )}
                </Card>
              )
            })}
          </div>
        )}
      </QueryState>
      {!canLink && <p className="text-xs text-fg-subtle">Tu rol no permite vincular cuentas de código.</p>}
      <ConfirmDialog
        open={disconnecting !== null}
        onOpenChange={(o) => !o && setDisconnecting(null)}
        title="Desconectar integración"
        description={disconnecting ? `Se borrará el acceso guardado a ${PROVIDER[disconnecting.provider].name}. Los procesos vinculados dejarán de sincronizarse.` : undefined}
        confirmLabel="Desconectar"
        onConfirm={() => disconnect.mutateAsync(disconnecting?.provider ?? "github")}
      />
    </div>
  )
}
