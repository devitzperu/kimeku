import { Link } from "@tanstack/react-router"
import { ThemeToggle } from "@/components/theme-toggle"

export function AuthLayout({ children }: { children: React.ReactNode }) {
  return (
    <div className="relative flex min-h-screen flex-col overflow-hidden bg-bg">
      <div className="bg-grid bg-grid-mask pointer-events-none absolute inset-0 opacity-50" aria-hidden />
      <header className="relative z-10 flex items-center justify-between px-6 py-5">
        <Link to="/" className="flex items-baseline gap-2 rounded-md">
          <span className="font-bold text-2xl">kimeku</span>
        </Link>
        <ThemeToggle />
      </header>
      <main className="relative z-10 flex flex-1 items-center justify-center px-6 pb-12">
        <div className="w-full max-w-md">{children}</div>
      </main>
      <footer className="relative z-10 px-6 py-4 text-center font-mono text-[10px] uppercase tracking-widest text-fg-subtle">
        documentación de procesos · trazabilidad · open source
      </footer>
    </div>
  )
}
