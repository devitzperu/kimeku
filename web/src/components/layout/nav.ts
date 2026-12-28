import type { LinkProps } from "@tanstack/react-router"
import {
  BookOpen,
  Building2,
  Clock,
  FileCode,
  GitBranch,
  Home,
  KeyRound,
  Layers,
  ListTodo,
  Mail,
  ScrollText,
  Plug,
  Tag,
  UserCog,
  Users,
  Workflow,
  type LucideIcon,
} from "lucide-react"
import type { Role } from "@/api/client"

export type NavItem = {
  to: NonNullable<LinkProps["to"]>
  label: string
  icon: LucideIcon
  ribbon?: string
  roles?: Role[]
  /** Enlace fuera de la SPA (lo sirve el servidor), p. ej. /docs. */
  external?: boolean
}

export type NavGroup = { title: string; items: NavItem[] }

export const NAV_GROUPS: NavGroup[] = [
  {
    title: "Documentación",
    items: [
      { to: "/", label: "Resumen", icon: Home, ribbon: "01" },
      { to: "/procesos", label: "Procesos", icon: Layers, ribbon: "02" },
      { to: "/bitacora", label: "Bitácora", icon: BookOpen, ribbon: "03" },
      { to: "/historial", label: "Historial", icon: Clock, ribbon: "04" },
      { to: "/flows", label: "Flujos", icon: Workflow, ribbon: "05" },
      { to: "/todos", label: "Actividades", icon: ListTodo, ribbon: "06" },
    ],
  },
  {
    title: "Organización",
    items: [
      { to: "/areas", label: "Áreas", icon: Building2, ribbon: "A", roles: ["ADMIN"] },
      { to: "/organigrama", label: "Organigrama", icon: GitBranch, ribbon: "B", roles: ["ADMIN"] },
      { to: "/clientes", label: "Clientes", icon: Users, ribbon: "C", roles: ["ADMIN"] },
    ],
  },
  {
    title: "Configuración",
    items: [
      { to: "/configuracion/tags", label: "Etiquetas", icon: Tag, ribbon: "D" },
      { to: "/configuracion/usuarios", label: "Usuarios", icon: UserCog, ribbon: "E", roles: ["ADMIN"] },
      { to: "/configuracion/invitaciones", label: "Invitaciones", icon: Mail, ribbon: "F", roles: ["ADMIN"] },
      { to: "/configuracion/api-keys", label: "API Keys", icon: KeyRound, ribbon: "G" },
      { to: "/configuracion/integraciones", label: "Integraciones", icon: Plug, ribbon: "H", roles: ["ADMIN", "EDITOR"] },
      { to: "/configuracion/auditoria", label: "Auditoría", icon: ScrollText, ribbon: "I", roles: ["ADMIN"] },
      { to: "/docs" as NavItem["to"], label: "Docs API", icon: FileCode, ribbon: "J", external: true },
    ],
  },
]

export function visibleGroups(role: Role): NavGroup[] {
  return NAV_GROUPS.map((g) => ({ ...g, items: g.items.filter((it) => !it.roles || it.roles.includes(role)) })).filter(
    (g) => g.items.length > 0,
  )
}

export function isActive(pathname: string, to: string): boolean {
  return pathname === to || (to !== "/" && pathname.startsWith(`${to}/`)) || (to !== "/" && pathname === to)
}
