import { describe, expect, it } from "vitest"
import { describeChange, flatten, getProjection, keyboardMove, moveNode, type TreeNode } from "./tree-utils"

const tree = (): TreeNode[] => [
  { id: "a", title: "A", children: [{ id: "a1", title: "A1" }, { id: "a2", title: "A2" }] },
  { id: "b", title: "B" },
  { id: "c", title: "C", children: [{ id: "c1", title: "C1" }] },
]

describe("árbol de procesos", () => {
  it("aplana respetando los nodos plegados", () => {
    expect(flatten(tree()).map((f) => `${f.id}:${f.depth}`)).toEqual(["a:0", "a1:1", "a2:1", "b:0", "c:0", "c1:1"])
    expect(flatten(tree(), new Set(["a"])).map((f) => f.id)).toEqual(["a", "b", "c", "c1"])
  })

  it("reordena entre hermanos y lo describe como 'reorder'", () => {
    const before = tree()
    const after = moveNode(before, "b", null, 0)
    expect(after.map((n) => n.id)).toEqual(["b", "a", "c"])
    expect(describeChange(before, after, "b")).toEqual({ type: "reorder", parentId: null, orderedIds: ["b", "a", "c"] })
  })

  it("mueve a otro padre y lo describe como 'move'", () => {
    const before = tree()
    const after = moveNode(before, "b", "a", 1)
    expect(after.find((n) => n.id === "a")?.children?.map((n) => n.id)).toEqual(["a1", "b", "a2"])
    expect(describeChange(before, after, "b")).toEqual({
      type: "move",
      id: "b",
      fromParentId: null,
      toParentId: "a",
      index: 1,
      orderedIds: ["a1", "b", "a2"],
    })
  })

  it("impide ciclos (mover un nodo dentro de su descendiente)", () => {
    const t = tree()
    expect(moveNode(t, "a", "a1", 0)).toBe(t)
    expect(moveNode(t, "a", "a", 0)).toBe(t)
  })

  it("proyecta la profundidad según el desplazamiento horizontal", () => {
    const flat = flatten(tree())
    // Arrastrar "b" a la derecha un nivel sobre su posición: pasa a ser hijo de "a".
    expect(getProjection(flat, "b", "b", 20, 20)).toMatchObject({ depth: 1, parentId: "a" })
    // Sin desplazamiento, sigue en la raíz.
    expect(getProjection(flat, "b", "b", 0, 20)).toMatchObject({ depth: 0, parentId: null })
    // No puede quedar más profundo que su anterior + 1.
    expect(getProjection(flat, "b", "b", 200, 20).depth).toBe(2)
  })

  it("mueve con teclado: subir, bajar, sangrar y quitar sangría", () => {
    let t = tree()
    t = keyboardMove(t, "b", "up")
    expect(t.map((n) => n.id)).toEqual(["b", "a", "c"])
    t = keyboardMove(t, "c", "indent")
    expect(t.find((n) => n.id === "a")?.children?.map((n) => n.id)).toEqual(["a1", "a2", "c"])
    t = keyboardMove(t, "c", "outdent")
    expect(t.map((n) => n.id)).toEqual(["b", "a", "c"])
    expect(keyboardMove(t, "b", "up")).toBe(t)
  })
})
