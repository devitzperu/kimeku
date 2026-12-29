/**
 * Verifica que `dist/` funciona con la CSP del servidor (kimeku-server/src/web.rs):
 *   script-src 'self' (sin inline), connect/img/font/style desde 'self', sin CDNs.
 * - index.html: solo <script src="/..."> (ningún script inline) y ningún recurso externo.
 * - CSS: sin url(http...) ni @import externos.
 * - JS: sin cargas de recursos externos; las URLs que aparecen en el código deben estar
 *   en la lista de constantes conocidas (enlaces de documentación, namespaces XML…).
 */
import { readdir, readFile, stat } from "node:fs/promises"
import { join, resolve } from "node:path"

const dist = resolve(import.meta.dir, "..", process.argv[2] ?? "dist")
const problems: string[] = []

// Hosts que aparecen como texto en librerías pero nunca se cargan.
const KNOWN_HOSTS = new Set([
  "www.w3.org", // namespaces SVG/XHTML
  "react.dev", // enlaces de errores de React
  "reactflow.dev", // atribución de React Flow (oculta con proOptions)
  "json-schema.org", // $schema en zod (toJSONSchema)
  "tailwindcss.com", // comentario de licencia
  "localhost", // valor por defecto de TanStack Router fuera del navegador
  "api.ejemplo.com", // placeholder del editor de flows
  "prosemirror.net", // mensajes de error de ProseMirror (editor Markdown)
  "vuejs.org", // mensajes de error de Vue (componentes internos de Milkdown)
  "github.com", // enlaces en mensajes de error de date-fns y hast-util-to-jsx-runtime (react-markdown)
])

async function files(dir: string): Promise<string[]> {
  const out: string[] = []
  for (const name of await readdir(dir)) {
    const p = join(dir, name)
    if ((await stat(p)).isDirectory()) out.push(...(await files(p)))
    else out.push(p)
  }
  return out
}

const html = await readFile(join(dist, "index.html"), "utf8")
for (const m of html.matchAll(/<script\b([^>]*)>([\s\S]*?)<\/script>/gi)) {
  const attrs = m[1] ?? ""
  const body = (m[2] ?? "").trim()
  const src = /\bsrc="([^"]+)"/.exec(attrs)?.[1]
  if (!src) problems.push("index.html: <script> inline (bloqueado por la CSP)")
  else if (!src.startsWith("/")) problems.push(`index.html: script externo ${src}`)
  if (body) problems.push("index.html: <script> con contenido inline")
}
for (const m of html.matchAll(/\b(?:src|href)="(https?:)?\/\/[^"]+"/gi)) problems.push(`index.html: recurso externo ${m[0]}`)
if (/\son[a-z]+="/i.test(html)) problems.push("index.html: manejador de evento inline (on...=)")

const all = await files(dist)
const hosts = new Map<string, Set<string>>()
for (const f of all) {
  if (!/\.(js|css|html|json)$/.test(f)) continue
  const text = await readFile(f, "utf8")
  const rel = f.slice(dist.length + 1)
  if (f.endsWith(".css")) {
    if (/url\(\s*["']?(https?:)?\/\//i.test(text)) problems.push(`${rel}: url() externa en CSS`)
    if (/@import\s+(url\()?["']?(https?:)?\/\//i.test(text)) problems.push(`${rel}: @import externo en CSS`)
  }
  if (f.endsWith(".js")) {
    if (/\bimport\(\s*["'`]https?:\/\//.test(text)) problems.push(`${rel}: import() de un origen externo`)
    if (/\b(?:fetch|importScripts)\(\s*["'`]https?:\/\//.test(text)) problems.push(`${rel}: petición a un origen externo`)
  }
  for (const m of text.matchAll(/https?:\/\/([a-zA-Z0-9.-]+)/g)) {
    const host = m[1] ?? ""
    if (!hosts.has(host)) hosts.set(host, new Set())
    hosts.get(host)!.add(rel)
  }
}
for (const [host, where] of hosts) {
  if (!KNOWN_HOSTS.has(host)) problems.push(`URL externa no revisada: ${host} (en ${[...where].join(", ")})`)
}

if (problems.length) {
  console.error("✗ dist/ no cumple la CSP:\n  - " + problems.join("\n  - "))
  process.exit(1)
}
console.log(`✓ dist/ compatible con la CSP (${all.length} archivos; sin scripts inline ni recursos externos)`)
