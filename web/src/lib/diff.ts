/**
 * Utilidades de diff para el visor de versiones y la línea de tiempo.
 * - `diffLines`: diff de líneas (algoritmo de Myers, O((N+M)·D)).
 * - `diffFields`: cambios campo a campo entre dos instantáneas JSON.
 */

export type LineOp =
  | { type: "equal"; text: string; oldNo: number; newNo: number }
  | { type: "del"; text: string; oldNo: number }
  | { type: "add"; text: string; newNo: number }

export function splitLines(text: string): string[] {
  if (text === "") return []
  const lines = text.replace(/\r\n?/g, "\n").split("\n")
  // Un salto final no crea una línea vacía extra.
  if (lines.length > 1 && lines[lines.length - 1] === "") lines.pop()
  return lines
}

/** Diff de líneas entre `before` y `after`. */
export function diffLines(before: string, after: string): LineOp[] {
  const a = splitLines(before)
  const b = splitLines(after)

  // Prefijo y sufijo comunes: reduce el trabajo del caso típico (pocos cambios).
  let start = 0
  while (start < a.length && start < b.length && a[start] === b[start]) start++
  let endA = a.length
  let endB = b.length
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--
    endB--
  }

  const ops: LineOp[] = []
  for (let i = 0; i < start; i++) ops.push({ type: "equal", text: a[i]!, oldNo: i + 1, newNo: i + 1 })
  for (const op of myers(a.slice(start, endA), b.slice(start, endB))) {
    if (op.type === "equal") ops.push({ ...op, oldNo: op.oldNo + start, newNo: op.newNo + start })
    else if (op.type === "del") ops.push({ ...op, oldNo: op.oldNo + start })
    else ops.push({ ...op, newNo: op.newNo + start })
  }
  for (let i = endA, j = endB; i < a.length; i++, j++) ops.push({ type: "equal", text: a[i]!, oldNo: i + 1, newNo: j + 1 })
  return ops
}

/** Myers con registro de "trace" para reconstruir el camino (líneas numeradas desde 1). */
function myers(a: string[], b: string[]): LineOp[] {
  const n = a.length
  const m = b.length
  if (n === 0) return b.map((text, j) => ({ type: "add", text, newNo: j + 1 }))
  if (m === 0) return a.map((text, i) => ({ type: "del", text, oldNo: i + 1 }))

  const max = n + m
  const offset = max
  let v = new Int32Array(2 * max + 2)
  const trace: Int32Array[] = []

  outer: for (let d = 0; d <= max; d++) {
    trace.push(v.slice())
    const next = v
    for (let k = -d; k <= d; k += 2) {
      let x: number
      if (k === -d || (k !== d && v[offset + k - 1]! < v[offset + k + 1]!)) x = v[offset + k + 1]!
      else x = v[offset + k - 1]! + 1
      let y = x - k
      while (x < n && y < m && a[x] === b[y]) {
        x++
        y++
      }
      next[offset + k] = x
      if (x >= n && y >= m) break outer
    }
    v = next
  }

  // Reconstrucción hacia atrás: trace[d] es el estado de `v` al empezar la ronda d.
  const ops: LineOp[] = []
  let x = n
  let y = m
  for (let d = trace.length - 1; d >= 0; d--) {
    const vd = trace[d]!
    const k = x - y
    let prevK: number
    if (k === -d || (k !== d && vd[offset + k - 1]! < vd[offset + k + 1]!)) prevK = k + 1
    else prevK = k - 1
    const prevX = d === 0 ? 0 : vd[offset + prevK]!
    const prevY = prevX - prevK
    while (x > prevX && y > prevY) {
      ops.push({ type: "equal", text: a[x - 1]!, oldNo: x, newNo: y })
      x--
      y--
    }
    if (d > 0) {
      if (x === prevX) ops.push({ type: "add", text: b[y - 1]!, newNo: y })
      else ops.push({ type: "del", text: a[x - 1]!, oldNo: x })
    }
    x = prevX
    y = prevY
  }
  while (x > 0 && y > 0) {
    ops.push({ type: "equal", text: a[x - 1]!, oldNo: x, newNo: y })
    x--
    y--
  }
  return ops.toReversed()
}

export function diffStats(ops: LineOp[]): { added: number; removed: number } {
  let added = 0
  let removed = 0
  for (const op of ops) {
    if (op.type === "add") added++
    else if (op.type === "del") removed++
  }
  return { added, removed }
}

/** Bloques para mostrar: cambios con `context` líneas alrededor; el resto se colapsa. */
export type DiffHunk = { kind: "lines"; ops: LineOp[] } | { kind: "collapsed"; ops: LineOp[] }

export function toHunks(ops: LineOp[], context = 3): DiffHunk[] {
  const keep = Array.from({ length: ops.length }, () => false)
  ops.forEach((op, i) => {
    if (op.type === "equal") return
    for (let j = Math.max(0, i - context); j <= Math.min(ops.length - 1, i + context); j++) keep[j] = true
  })
  const hunks: DiffHunk[] = []
  let i = 0
  while (i < ops.length) {
    const kind = keep[i] ? "lines" : "collapsed"
    const chunk: LineOp[] = []
    while (i < ops.length && (keep[i] ? "lines" : "collapsed") === kind) chunk.push(ops[i++]!)
    // Colapsar menos de 4 líneas no ahorra espacio.
    if (kind === "collapsed" && chunk.length < 4) hunks.push({ kind: "lines", ops: chunk })
    else hunks.push({ kind, ops: chunk })
  }
  // Fusiona bloques "lines" contiguos.
  return hunks.reduce<DiffHunk[]>((acc, h) => {
    const last = acc[acc.length - 1]
    if (last && last.kind === "lines" && h.kind === "lines") last.ops.push(...h.ops)
    else acc.push(h)
    return acc
  }, [])
}

// ── Cambios de campos ──────────────────────────────────────────────────

export type FieldChange = {
  field: string
  kind: "added" | "removed" | "changed"
  before: unknown
  after: unknown
}

export function isEqualJson(a: unknown, b: unknown): boolean {
  if (Object.is(a, b)) return true
  if (typeof a !== typeof b || a === null || b === null || typeof a !== "object") return false
  if (Array.isArray(a) !== Array.isArray(b)) return false
  if (Array.isArray(a)) {
    const bb = b as unknown[]
    return a.length === bb.length && a.every((x, i) => isEqualJson(x, bb[i]))
  }
  const ao = a as Record<string, unknown>
  const bo = b as Record<string, unknown>
  const keys = new Set([...Object.keys(ao), ...Object.keys(bo)])
  for (const k of keys) if (!isEqualJson(ao[k], bo[k])) return false
  return true
}

const isEmpty = (v: unknown) => v === undefined || v === null

/**
 * Lista los campos que cambian entre `before` y `after` (nivel superior).
 * `ignore`: campos que no interesan (p. ej. `updatedAt`). `order`: orden preferido.
 */
export function diffFields(
  before: Record<string, unknown> | null | undefined,
  after: Record<string, unknown> | null | undefined,
  options: { ignore?: string[]; order?: string[] } = {},
): FieldChange[] {
  const b = before ?? {}
  const a = after ?? {}
  const ignore = new Set(options.ignore ?? [])
  const keys = [...new Set([...Object.keys(b), ...Object.keys(a)])].filter((k) => !ignore.has(k))
  const order = options.order ?? []
  keys.sort((x, y) => {
    const ix = order.indexOf(x)
    const iy = order.indexOf(y)
    if (ix !== -1 || iy !== -1) return (ix === -1 ? Infinity : ix) - (iy === -1 ? Infinity : iy)
    return 0
  })
  const changes: FieldChange[] = []
  for (const field of keys) {
    const bv = b[field]
    const av = a[field]
    if (isEqualJson(bv, av)) continue
    const kind = isEmpty(bv) ? "added" : isEmpty(av) ? "removed" : "changed"
    changes.push({ field, kind, before: bv, after: av })
  }
  return changes
}

/** Texto legible para un valor de campo. */
export function formatValue(v: unknown): string {
  if (v === undefined || v === null || v === "") return "—"
  if (typeof v === "string") return v
  if (typeof v === "number" || typeof v === "boolean") return String(v)
  return JSON.stringify(v, null, 2)
}

/** ¿Conviene mostrar el campo como diff de líneas? (texto largo o con saltos de línea) */
export function isMultiline(v: unknown): boolean {
  return typeof v === "string" && (v.includes("\n") || v.length > 120)
}
