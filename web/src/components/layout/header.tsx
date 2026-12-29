import type { Me } from "@/api/client"
import { GlobalSearch } from "@/components/shared/global-search"
import { ThemeToggle } from "@/components/theme-toggle"
import { MobileNav } from "./mobile-nav"
import { UserMenu } from "./user-menu"

export function Header({ me }: { me: Me }) {
  return (
    <header className="sticky top-0 z-30 flex h-14 items-center gap-3 border-b border-border bg-bg/80 px-4 backdrop-blur md:px-6">
      <MobileNav role={me.role} />
      <div className="flex-1 max-w-md">
        <GlobalSearch />
      </div>
      <div className="ml-auto flex items-center gap-1.5">
        <ThemeToggle />
        <UserMenu me={me} />
      </div>
    </header>
  )
}
