import * as React from "react"
import { Link, useRouterState } from "@tanstack/react-router"
import { ChevronsLeft, ChevronsRight } from "lucide-react"
import type { Role } from "@/api/client"
import { Button } from "@/components/ui/button"
import { Tooltip, TooltipContent, TooltipProvider, TooltipTrigger } from "@/components/ui/tooltip"
import { cn } from "@/lib/utils"
import { Brand } from "./brand"
import { isActive, type NavItem, visibleGroups } from "./nav"

const STORAGE_KEY = "kimeku-sidebar-collapsed"

function readCollapsed(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) === "1"
  } catch {
    return false
  }
}

export function NavLink({
  item,
  pathname,
  collapsed = false,
  onNavigate,
}: {
  item: NavItem
  pathname: string
  collapsed?: boolean
  onNavigate?: () => void
}) {
  const active = !item.external && isActive(pathname, item.to)
  const className = cn(
    "group relative flex items-center gap-3 rounded-md px-3 py-2 text-sm transition-colors",
    active ? "bg-accent-subtle text-accent" : "text-fg-muted hover:bg-subtle hover:text-fg",
  )
  const content = (
    <>
      {active && !collapsed && <span className="absolute left-0 top-1.5 bottom-1.5 w-0.5 rounded-full bg-accent" />}
      <item.icon className="h-4 w-4 shrink-0" aria-hidden />
      {collapsed ? (
        <span className="sr-only">{item.label}</span>
      ) : (
        <>
          <span className="flex-1 truncate">{item.label}</span>
          {item.ribbon && (
            <span
              className="font-mono text-[10px] uppercase tracking-wider text-fg-subtle group-hover:text-fg-muted"
              aria-hidden
            >
              {item.ribbon}
            </span>
          )}
        </>
      )}
    </>
  )
  if (item.external) {
    return (
      <a href={item.to} className={className} onClick={onNavigate} target="_blank" rel="noopener">
        {content}
      </a>
    )
  }
  return (
    <Link to={item.to} className={className} onClick={onNavigate} aria-current={active ? "page" : undefined}>
      {content}
    </Link>
  )
}

export function Sidebar({ role }: { role: Role }) {
  const [collapsed, setCollapsed] = React.useState(readCollapsed)
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const groups = visibleGroups(role)

  const toggle = () => {
    setCollapsed((c) => {
      const next = !c
      try {
        localStorage.setItem(STORAGE_KEY, next ? "1" : "0")
      } catch {
        /* sin almacenamiento */
      }
      return next
    })
  }

  return (
    <TooltipProvider delayDuration={200}>
      <aside
        className={cn(
          "hidden md:flex sticky top-0 h-screen flex-col border-r border-border bg-bg transition-[width] duration-200 ease-out",
          collapsed ? "w-16" : "w-64",
        )}
        aria-label="Barra lateral"
      >
        <div className={cn("px-4 py-5", collapsed && "flex justify-center px-2")}>
          <Link to="/" aria-label="Kimeku, ir al resumen" className="inline-flex rounded-md">
            <Brand collapsed={collapsed} />
          </Link>
        </div>

        <nav className="flex-1 overflow-y-auto px-2 pb-4" aria-label="Navegación principal">
          {groups.map((group, gi) => (
            <div key={group.title} className={cn("mt-3", gi > 0 && "mt-6")}>
              {collapsed ? (
                gi > 0 && <hr className="mx-2 my-3 border-0 h-px bg-border" />
              ) : (
                <p className="px-3 pb-2 font-mono text-[10px] uppercase tracking-widest text-fg-subtle">{group.title}</p>
              )}
              <ul className="space-y-0.5">
                {group.items.map((item) => (
                  <li key={item.to}>
                    {collapsed ? (
                      <Tooltip>
                        <TooltipTrigger asChild>
                          <NavLink item={item} pathname={pathname} collapsed />
                        </TooltipTrigger>
                        <TooltipContent side="right">{item.label}</TooltipContent>
                      </Tooltip>
                    ) : (
                      <NavLink item={item} pathname={pathname} />
                    )}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </nav>

        <div className={cn("border-t border-border p-2", collapsed && "px-1")}>
          <Button
            variant="ghost"
            size={collapsed ? "icon-sm" : "sm"}
            onClick={toggle}
            className={cn("w-full justify-center gap-2", !collapsed && "justify-start")}
            aria-label={collapsed ? "Expandir barra lateral" : "Colapsar barra lateral"}
            aria-expanded={!collapsed}
          >
            {collapsed ? (
              <ChevronsRight className="h-4 w-4" />
            ) : (
              <>
                <ChevronsLeft className="h-4 w-4" />
                <span className="font-mono text-[10px] uppercase tracking-widest">Colapsar</span>
              </>
            )}
          </Button>
        </div>
      </aside>
    </TooltipProvider>
  )
}
