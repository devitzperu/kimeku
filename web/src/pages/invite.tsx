import * as React from "react"
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query"
import { Link, useNavigate, useParams } from "@tanstack/react-router"
import { Loader2, MailX } from "lucide-react"
import * as z from "zod/mini"
import { homeForRole, meQueryKey, toMe } from "@/api/auth"
import { api, ApiError, setCsrfToken, unwrap } from "@/api/client"
import { errorMessage } from "@/api/query"
import { EmptyState } from "@/components/layout/empty-state"
import { ROLE_LABEL } from "@/components/layout/user-menu"
import { PasswordInput } from "@/components/shared/password-input"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { Skeleton } from "@/components/ui/skeleton"
import { AuthLayout } from "./auth-layout"

export const MIN_PASSWORD = 12

const acceptSchema = z
  .object({
    name: z.string().check(z.trim(), z.minLength(2, { error: "Escribe tu nombre" }), z.maxLength(120)),
    password: z.string().check(z.minLength(MIN_PASSWORD, { error: `Mínimo ${MIN_PASSWORD} caracteres` }), z.maxLength(1024)),
    confirm: z.string(),
  })
  .check(z.refine((v) => v.password === v.confirm, { path: ["confirm"], error: "Las contraseñas no coinciden" }))

type Errors = Partial<Record<"name" | "password" | "confirm", string>>

export function InvitePage() {
  const { token } = useParams({ from: "/invite/$token" })
  const navigate = useNavigate()
  const qc = useQueryClient()
  const [name, setName] = React.useState("")
  const [password, setPassword] = React.useState("")
  const [confirm, setConfirm] = React.useState("")
  const [errors, setErrors] = React.useState<Errors>({})

  const invitation = useQuery({
    queryKey: ["invitation", token],
    queryFn: () => unwrap(api.GET("/api/auth/invitations/{token}", { params: { path: { token } } })),
    retry: false,
    meta: { silentError: true },
  })

  const accept = useMutation({
    mutationFn: async (body: { name: string; password: string }) =>
      toMe(await unwrap(api.POST("/api/auth/invitations/{token}/accept", { params: { path: { token } }, body }))),
    meta: { silentError: true },
    onSuccess: (me) => {
      setCsrfToken(me.csrfToken ?? null)
      qc.setQueryData(meQueryKey, me)
      void navigate({ to: homeForRole(me.role), replace: true })
    },
  })

  const onSubmit = (e: React.FormEvent) => {
    e.preventDefault()
    const parsed = acceptSchema.safeParse({ name, password, confirm })
    if (!parsed.success) {
      const fe: Errors = {}
      for (const i of parsed.error.issues) fe[i.path[0] as keyof Errors] ??= i.message
      setErrors(fe)
      return
    }
    setErrors({})
    accept.mutate({ name: parsed.data.name, password: parsed.data.password })
  }

  if (invitation.isPending) {
    return (
      <AuthLayout>
        <div className="space-y-3 rounded-2xl border border-border bg-elevated p-8" aria-busy="true">
          <Skeleton className="h-4 w-24" />
          <Skeleton className="h-7 w-48" />
          <Skeleton className="h-10 w-full" />
          <Skeleton className="h-10 w-full" />
        </div>
      </AuthLayout>
    )
  }

  if (invitation.isError) {
    const notFound = invitation.error instanceof ApiError && invitation.error.status === 404
    return (
      <AuthLayout>
        <EmptyState
          icon={<MailX className="h-5 w-5" />}
          title={notFound ? "Invitación no válida" : "No se pudo cargar la invitación"}
          description={notFound ? "El enlace expiró o ya se usó. Pide una invitación nueva." : errorMessage(invitation.error)}
          action={
            <Button asChild variant="outline" size="sm">
              <Link to="/login" search={{ next: undefined }}>
                Ir al inicio de sesión
              </Link>
            </Button>
          }
        />
      </AuthLayout>
    )
  }

  const inv = invitation.data
  return (
    <AuthLayout>
      <div className="animate-fade-in rounded-2xl border border-border bg-elevated p-8 shadow-lg">
        <div className="mb-6 space-y-2">
          <p className="font-mono text-[10px] uppercase tracking-widest text-fg-subtle">◆ Invitación</p>
          <h1 className="font-semibold text-2xl tracking-tight">Crea tu cuenta</h1>
          <p className="text-sm text-fg-muted">
            Te invitaron a {inv.organizationName || "Kimeku"} como{" "}
            <strong className="text-fg">{ROLE_LABEL[inv.role as keyof typeof ROLE_LABEL] ?? inv.role}</strong>
            {inv.clientName ? <> del cliente {inv.clientName}</> : null}.
          </p>
        </div>
        <form onSubmit={onSubmit} className="space-y-4" noValidate>
          <div className="space-y-1.5">
            <Label htmlFor="inv-email">Correo</Label>
            <Input id="inv-email" value={inv.email} readOnly disabled autoComplete="username" />
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="inv-name">Nombre</Label>
            <Input
              id="inv-name"
              value={name}
              onChange={(e) => setName(e.target.value)}
              autoComplete="name"
              aria-invalid={Boolean(errors.name)}
              aria-describedby={errors.name ? "inv-name-error" : undefined}
              autoFocus
            />
            {errors.name && <p id="inv-name-error" className="text-xs text-danger">{errors.name}</p>}
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="inv-password">Contraseña</Label>
            <PasswordInput
              id="inv-password"
              value={password}
              onChange={setPassword}
              minLength={MIN_PASSWORD}
              required
              aria-invalid={Boolean(errors.password)}
              aria-describedby={errors.password ? "inv-password-error" : undefined}
            />
            {errors.password && <p id="inv-password-error" className="text-xs text-danger">{errors.password}</p>}
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="inv-confirm">Repite la contraseña</Label>
            <PasswordInput
              id="inv-confirm"
              value={confirm}
              onChange={setConfirm}
              showSuggest={false}
              showStrength={false}
              showCopy={false}
              aria-invalid={Boolean(errors.confirm)}
              aria-describedby={errors.confirm ? "inv-confirm-error" : undefined}
            />
            {errors.confirm && <p id="inv-confirm-error" className="text-xs text-danger">{errors.confirm}</p>}
          </div>
          {accept.isError && (
            <p role="alert" className="rounded-md border border-danger/30 bg-danger-subtle px-3 py-2 text-xs text-danger">
              {errorMessage(accept.error)}
            </p>
          )}
          <Button type="submit" className="w-full" disabled={accept.isPending}>
            {accept.isPending && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            Crear cuenta y entrar
          </Button>
        </form>
      </div>
    </AuthLayout>
  )
}
