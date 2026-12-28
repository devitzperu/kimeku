import { useNavigate } from "@tanstack/react-router"
import { LogOut, ShieldCheck, User as UserIcon } from "lucide-react"
import { useLogout } from "@/api/auth"
import type { Me } from "@/api/client"
import { Avatar, AvatarFallback, AvatarImage } from "@/components/ui/avatar"
import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuLabel,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"

export const ROLE_LABEL: Record<Me["role"], string> = {
  ADMIN: "Administrador",
  EDITOR: "Editor",
  VIEWER: "Lector",
  CLIENT: "Cliente",
}

export function initials(name: string): string {
  return (
    name
      .split(/\s+/)
      .filter(Boolean)
      .map((s) => s[0])
      .join("")
      .slice(0, 2)
      .toUpperCase() || "U"
  )
}

export function UserMenu({ me, showProfile = true }: { me: Me; showProfile?: boolean }) {
  const logout = useLogout()
  const navigate = useNavigate()

  return (
    <DropdownMenu>
      <DropdownMenuTrigger asChild>
        <Button variant="ghost" size="icon" aria-label="Menú de usuario">
          <Avatar className="h-7 w-7">
            {me.image && <AvatarImage src={me.image} alt="" />}
            <AvatarFallback className="bg-accent-subtle text-accent text-xs">{initials(me.name)}</AvatarFallback>
          </Avatar>
        </Button>
      </DropdownMenuTrigger>
      <DropdownMenuContent align="end" className="w-56">
        <DropdownMenuLabel className="space-y-1">
          <p className="font-sans normal-case tracking-normal text-sm text-fg">{me.name}</p>
          <p className="font-mono text-[10px] tracking-normal normal-case text-fg-subtle truncate">{me.email}</p>
        </DropdownMenuLabel>
        <DropdownMenuSeparator />
        <div className="px-2 py-1.5 flex items-center gap-2">
          <ShieldCheck className="h-3.5 w-3.5 text-accent" aria-hidden />
          <span className="text-[11px] font-mono uppercase tracking-wider text-fg-muted">Rol: {ROLE_LABEL[me.role]}</span>
        </div>
        <DropdownMenuSeparator />
        {showProfile && (
          <DropdownMenuItem onSelect={() => void navigate({ to: "/configuracion/perfil" })}>
            <UserIcon className="mr-2 h-3.5 w-3.5" />
            <span className="font-sans normal-case tracking-normal">Mi perfil</span>
          </DropdownMenuItem>
        )}
        <DropdownMenuItem
          disabled={logout.isPending}
          onSelect={() =>
            logout.mutate(undefined, {
              onSettled: () => void navigate({ to: "/login", search: { next: undefined }, replace: true }),
            })
          }
        >
          <LogOut className="mr-2 h-3.5 w-3.5" />
          <span className="font-sans normal-case tracking-normal">Cerrar sesión</span>
        </DropdownMenuItem>
      </DropdownMenuContent>
    </DropdownMenu>
  )
}
