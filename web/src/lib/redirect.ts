/** Solo rutas internas de la SPA (evita redirecciones abiertas con `?next=`). */
export function safeNext(next: unknown): string | undefined {
  if (typeof next !== "string") return undefined
  if (!next.startsWith("/") || next.startsWith("//") || next.startsWith("/\\")) return undefined
  if (next.startsWith("/api/") || next === "/login" || next.startsWith("/login?")) return undefined
  return next
}
