import { render, screen, within } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { describe, expect, it } from "vitest"
import { diffFields, diffLines, diffStats, toHunks } from "@/lib/diff"
import { DiffViewer, LineDiff } from "./diff-viewer"

/** Reconstruye ambos textos a partir de las operaciones (propiedad que todo diff debe cumplir). */
function rebuild(ops: ReturnType<typeof diffLines>) {
  return {
    before: ops.filter((o) => o.type !== "add").map((o) => o.text),
    after: ops.filter((o) => o.type !== "del").map((o) => o.text),
  }
}

describe("diffLines", () => {
  it("marca líneas añadidas, eliminadas e iguales con su numeración", () => {
    const ops = diffLines("a\nb\nc\nd", "a\nx\nc\nd\ne")
    expect(ops).toEqual([
      { type: "equal", text: "a", oldNo: 1, newNo: 1 },
      { type: "del", text: "b", oldNo: 2 },
      { type: "add", text: "x", newNo: 2 },
      { type: "equal", text: "c", oldNo: 3, newNo: 3 },
      { type: "equal", text: "d", oldNo: 4, newNo: 4 },
      { type: "add", text: "e", newNo: 5 },
    ])
    expect(diffStats(ops)).toEqual({ added: 2, removed: 1 })
  })

  it("reconstruye ambos textos en casos aleatorios", () => {
    let seed = 42
    const rand = () => {
      seed = (seed * 1103515245 + 12345) % 2 ** 31
      return seed / 2 ** 31
    }
    for (let t = 0; t < 300; t++) {
      const gen = () => Array.from({ length: Math.floor(rand() * 15) }, () => "abcde"[Math.floor(rand() * 5)]!)
      const a = gen()
      const b = gen()
      const r = rebuild(diffLines(a.join("\n"), b.join("\n")))
      expect(r.before).toEqual(a)
      expect(r.after).toEqual(b)
    }
  })

  it("trata CRLF igual que LF y textos vacíos", () => {
    expect(diffLines("a\r\nb\r\n", "a\nb\n").every((o) => o.type === "equal")).toBe(true)
    expect(diffLines("", "x")).toEqual([{ type: "add", text: "x", newNo: 1 }])
    expect(diffLines("x", "")).toEqual([{ type: "del", text: "x", oldNo: 1 }])
  })

  it("pliega las zonas largas sin cambios", () => {
    const before = Array.from({ length: 30 }, (_, i) => `l${i}`).join("\n")
    const after = before.replace("l15", "L15")
    const hunks = toHunks(diffLines(before, after), 2)
    expect(hunks.map((h) => h.kind)).toEqual(["collapsed", "lines", "collapsed"])
  })
})

describe("diffFields", () => {
  it("detecta campos añadidos, eliminados y modificados (comparación profunda)", () => {
    const changes = diffFields(
      { title: "A", tags: ["x"], parentId: "p1", updatedAt: "1", same: { a: 1 } },
      { title: "B", tags: ["x"], areaId: "z", updatedAt: "2", same: { a: 1 } },
      { ignore: ["updatedAt"], order: ["title"] },
    )
    expect(changes).toEqual([
      { field: "title", kind: "changed", before: "A", after: "B" },
      { field: "parentId", kind: "removed", before: "p1", after: undefined },
      { field: "areaId", kind: "added", before: undefined, after: "z" },
    ])
  })
})

describe("<DiffViewer>", () => {
  it("muestra los cambios de campos con etiquetas y un diff de líneas para textos largos", async () => {
    const user = userEvent.setup()
    const before = { title: "Despliegue", description: Array.from({ length: 20 }, (_, i) => `Paso ${i + 1}`).join("\n") }
    const after = { title: "Despliegue a producción", description: before.description.replace("Paso 10\n", "Paso 10 (revisado)\n") }
    render(<DiffViewer before={before} after={after} labels={{ title: "Título", description: "Descripción" }} />)

    const title = screen.getByText("Título").closest("li")!
    expect(within(title).getByText("modificado")).toBeInTheDocument()
    expect(within(title).getByText("Despliegue")).toBeInTheDocument()
    expect(within(title).getByText("Despliegue a producción")).toBeInTheDocument()

    const table = screen.getByRole("table", { name: "Cambios en Descripción" })
    const added = table.querySelectorAll('tr[data-op="add"]')
    const removed = table.querySelectorAll('tr[data-op="del"]')
    expect(added).toHaveLength(1)
    expect(removed).toHaveLength(1)
    expect(added[0]).toHaveTextContent("Paso 10 (revisado)")
    expect(removed[0]).toHaveTextContent("Paso 10")
    // Las líneas lejanas al cambio están plegadas y se pueden desplegar.
    const expand = screen.getAllByRole("button", { name: /líneas sin cambios/ })
    expect(expand.length).toBeGreaterThan(0)
    await user.click(expand[0]!)
    expect(screen.getByText("Paso 1")).toBeInTheDocument()
  })

  it("indica cuando no hay diferencias", () => {
    render(<DiffViewer before={{ a: 1 }} after={{ a: 1 }} />)
    expect(screen.getByText("No hay diferencias entre estas versiones")).toBeInTheDocument()
  })

  it("LineDiff anuncia el número de líneas añadidas y eliminadas", () => {
    render(<LineDiff before={"a\nb"} after={"a\nc\nd"} label="Código" />)
    expect(screen.getByLabelText("2 líneas añadidas")).toBeInTheDocument()
    expect(screen.getByLabelText("1 líneas eliminadas")).toBeInTheDocument()
  })
})
