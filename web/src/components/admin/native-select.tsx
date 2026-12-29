import * as React from "react"
import { cn } from "@/lib/utils"

/** `<select>` nativo con el estilo de los inputs (accesible y fácil de probar). */
export const NativeSelect = React.forwardRef<HTMLSelectElement, React.SelectHTMLAttributes<HTMLSelectElement>>(
  ({ className, children, ...props }, ref) => (
    <select
      ref={ref}
      className={cn(
        "h-9 w-full rounded-md border border-border bg-elevated px-3 text-sm text-fg shadow-xs transition-colors focus-visible:border-accent focus-visible:outline-none disabled:opacity-50",
        className,
      )}
      {...props}
    >
      {children}
    </select>
  ),
)
NativeSelect.displayName = "NativeSelect"
