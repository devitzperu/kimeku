import * as React from "react"
import { useNavigate, useSearch } from "@tanstack/react-router"
import { Loader2 } from "lucide-react"
import * as z from "zod/mini"
import { homeForRole, useLogin } from "@/api/auth"
import { errorMessage } from "@/api/query"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Label } from "@/components/ui/label"
import { safeNext } from "@/lib/redirect"
import { AuthLayout } from "./auth-layout"

// zod/mini: misma validación que zod 4 con mucho menos peso en el bundle inicial.
const loginSchema = z.object({
  email: z.email({ error: "Escribe un correo válido" }).check(z.maxLength(254, { error: "Correo demasiado largo" })),
  password: z.string().check(z.minLength(1, { error: "Escribe tu contraseña" }), z.maxLength(1024)),
})

type FieldErrors = Partial<Record<"email" | "password", string>>

export function LoginPage() {
  const search = useSearch({ from: "/login" })
  const navigate = useNavigate()
  const login = useLogin()
  const [errors, setErrors] = React.useState<FieldErrors>({})

  const onSubmit = (e: React.FormEvent<HTMLFormElement>) => {
    e.preventDefault()
    const fd = new FormData(e.currentTarget)
    const field = (k: string) => {
      const v = fd.get(k)
      return typeof v === "string" ? v : ""
    }
    const parsed = loginSchema.safeParse({ email: field("email").trim(), password: field("password") })
    if (!parsed.success) {
      const fe: FieldErrors = {}
      for (const issue of parsed.error.issues) {
        const k = issue.path[0] as keyof FieldErrors
        fe[k] ??= issue.message
      }
      setErrors(fe)
      return
    }
    setErrors({})
    login.mutate(parsed.data, {
      onSuccess: (me) => {
        const next = safeNext(search.next)
        const home = homeForRole(me.role)
        // Un CLIENT nunca entra al panel interno aunque venga en ?next=.
        const target = next && (me.role !== "CLIENT" || next.startsWith("/portal")) ? next : home
        void navigate({ to: target, replace: true })
      },
    })
  }

  return (
    <AuthLayout>
      <div className="animate-fade-in rounded-2xl border border-border bg-elevated p-8 shadow-lg">
        <div className="mb-8 space-y-2">
          <p className="font-mono text-[10px] uppercase tracking-widest text-fg-subtle">◆ Acceso · Sesión</p>
          <h1 className="font-semibold text-2xl tracking-tight">Bienvenido</h1>
          <p className="text-sm text-fg-muted">Ingresa para continuar documentando.</p>
        </div>
        <form onSubmit={onSubmit} className="space-y-4" noValidate>
          <div className="space-y-1.5">
            <Label htmlFor="email">Correo</Label>
            <Input
              id="email"
              name="email"
              type="email"
              autoComplete="email"
              placeholder="tu@empresa.com"
              required
              aria-invalid={Boolean(errors.email)}
              aria-describedby={errors.email ? "email-error" : undefined}
              autoFocus
            />
            {errors.email && (
              <p id="email-error" className="text-xs text-danger">
                {errors.email}
              </p>
            )}
          </div>
          <div className="space-y-1.5">
            <Label htmlFor="password">Contraseña</Label>
            <Input
              id="password"
              name="password"
              type="password"
              autoComplete="current-password"
              placeholder="••••••••"
              required
              aria-invalid={Boolean(errors.password)}
              aria-describedby={errors.password ? "password-error" : undefined}
            />
            {errors.password && (
              <p id="password-error" className="text-xs text-danger">
                {errors.password}
              </p>
            )}
          </div>

          {login.isError && (
            <p role="alert" className="rounded-md border border-danger/30 bg-danger-subtle px-3 py-2 text-xs text-danger">
              {login.error && "status" in login.error && login.error.status === 401
                ? "Correo o contraseña incorrectos"
                : errorMessage(login.error)}
            </p>
          )}

          <Button type="submit" className="w-full" disabled={login.isPending}>
            {login.isPending && <Loader2 className="h-4 w-4 animate-spin" aria-hidden />}
            Ingresar
          </Button>
        </form>
        <p className="mt-6 text-center text-xs text-fg-subtle">
          ¿No tienes cuenta? Pide una invitación a la persona administradora.
        </p>
      </div>
    </AuthLayout>
  )
}
