import { cn } from "@/lib/utils"

/** Marca de Kimeku (logo "k" + nombre). */
export function Brand({ collapsed = false, className }: { collapsed?: boolean; className?: string }) {
  return (
    <div className={cn("flex items-center gap-2", className)}>
      <div
        className="flex h-8 w-8 shrink-0 items-center justify-center rounded-md bg-accent text-accent-fg font-bold text-lg"
        aria-hidden
      >
        k
      </div>
      {!collapsed && <span className="font-bold text-lg leading-tight">kimeku</span>}
    </div>
  )
}
