import { Toaster as Sonner } from "sonner"
import { useTheme } from "@/lib/theme"

type ToasterProps = React.ComponentProps<typeof Sonner>

const Toaster = ({ ...props }: ToasterProps) => {
  const { theme } = useTheme()
  return (
    <Sonner
      theme={theme}
      className="toaster group"
      closeButton
      toastOptions={{
        classNames: {
          toast:
            "group toast group-[.toaster]:bg-elevated group-[.toaster]:text-fg group-[.toaster]:border-border group-[.toaster]:shadow-lg",
          description: "group-[.toast]:text-fg-muted",
          actionButton: "group-[.toast]:bg-accent group-[.toast]:text-accent-fg",
          cancelButton: "group-[.toast]:bg-muted group-[.toast]:text-fg-muted",
        },
      }}
      {...props}
    />
  )
}

export { Toaster }
