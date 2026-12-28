import Markdown, { type Components, defaultUrlTransform } from "react-markdown"
import remarkGfm from "remark-gfm"
import { cn } from "@/lib/utils"

/**
 * Muestra Markdown de forma segura: react-markdown construye elementos React
 * (sin `dangerouslySetInnerHTML`), el HTML crudo se muestra como texto (`skipHtml`)
 * y las URLs pasan por `safeUrl` (solo http(s), mailto, rutas relativas y /api/files).
 */
export function safeUrl(url: string): string {
  const cleaned = defaultUrlTransform(url)
  if (!cleaned) return ""
  if (cleaned.startsWith("/") && !cleaned.startsWith("//")) return cleaned
  if (cleaned.startsWith("#")) return cleaned
  return /^(https?:|mailto:)/i.test(cleaned) ? cleaned : ""
}

const components: Components = {
  a: ({ node: _node, href, children, ...props }) => {
    const external = typeof href === "string" && /^https?:/i.test(href)
    return (
      <a href={href} {...props} {...(external ? { target: "_blank", rel: "noopener noreferrer nofollow" } : {})}>
        {children}
      </a>
    )
  },
  img: ({ node: _node, src, alt, ...props }) =>
    src ? <img src={src} alt={alt ?? ""} loading="lazy" decoding="async" {...props} /> : null,
}

export function MarkdownView({
  source,
  className,
  emptyText = "Sin descripción",
}: {
  source: string | null | undefined
  className?: string
  emptyText?: string
}) {
  if (!source?.trim()) return <p className="text-sm text-fg-subtle italic">{emptyText}</p>
  return (
    <div className={cn("prose-doc", className)}>
      <Markdown
        remarkPlugins={[remarkGfm]}
        skipHtml
        urlTransform={safeUrl}
        components={components}
      >
        {source}
      </Markdown>
    </div>
  )
}
