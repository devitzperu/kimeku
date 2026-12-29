import * as React from "react"
import { useRouterState } from "@tanstack/react-router"
import { Menu } from "lucide-react"
import type { Role } from "@/api/client"
import { Button } from "@/components/ui/button"
import { Sheet, SheetContent, SheetDescription, SheetTitle, SheetTrigger } from "@/components/ui/sheet"
import { Brand } from "./brand"
import { visibleGroups } from "./nav"
import { NavLink } from "./sidebar"

export function MobileNav({ role }: { role: Role }) {
  const [open, setOpen] = React.useState(false)
  const pathname = useRouterState({ select: (s) => s.location.pathname })
  const groups = visibleGroups(role)

  return (
    <Sheet open={open} onOpenChange={setOpen}>
      <SheetTrigger asChild>
        <Button variant="ghost" size="icon" className="md:hidden" aria-label="Abrir navegación">
          <Menu className="h-5 w-5" />
        </Button>
      </SheetTrigger>
      <SheetContent side="left" className="w-72 px-4 overflow-y-auto">
        <SheetTitle className="sr-only">Navegación</SheetTitle>
        <SheetDescription className="sr-only">Secciones de Kimeku</SheetDescription>
        <Brand className="pt-2 pb-6" />
        <nav className="space-y-6" aria-label="Navegación principal">
          {groups.map((g) => (
            <div key={g.title}>
              <p className="px-2 pb-2 font-mono text-[10px] uppercase tracking-widest text-fg-subtle">{g.title}</p>
              <ul className="space-y-0.5">
                {g.items.map((it) => (
                  <li key={it.to}>
                    <NavLink item={it} pathname={pathname} onNavigate={() => setOpen(false)} />
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </nav>
      </SheetContent>
    </Sheet>
  )
}
