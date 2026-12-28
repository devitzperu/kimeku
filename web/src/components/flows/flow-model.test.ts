import { describe, expect, it } from "vitest"
import { defaultData, NODE_TYPES, parseFlowJson, toFlowJson, validateFlow, type FlowGraph } from "./flow-model"

describe("flow-model", () => {
  it("toFlowJson quita los campos internos de xyflow y redondea posiciones", () => {
    const json = toFlowJson(
      [
        { id: "s", type: "start", position: { x: 10.123456, y: 0 }, data: { label: "Inicio" }, selected: true, measured: { width: 1, height: 2 }, dragging: false } as never,
        { id: "e", type: "end", position: { x: 300, y: 0 }, data: { label: "Fin" } },
      ],
      [
        { id: "e1", source: "s", target: "e", sourceHandle: "out", selected: true, animated: true } as never,
        { id: "huerfana", source: "s", target: "no-existe" },
      ],
    )
    expect(json).toEqual({
      nodes: [
        { id: "s", type: "start", position: { x: 10.12, y: 0 }, data: { label: "Inicio" } },
        { id: "e", type: "end", position: { x: 300, y: 0 }, data: { label: "Fin" } },
      ],
      edges: [{ id: "e1", source: "s", target: "e", sourceHandle: "out" }],
    })
    // El resultado es JSON puro (se guarda tal cual en la API).
    expect(JSON.parse(JSON.stringify(json))).toEqual(json)
  })

  it("parseFlowJson normaliza datos de la v0.1 (tipos antiguos, ids de aristas faltantes)", () => {
    const g = parseFlowJson({
      nodes: [
        { id: "a", type: "http", position: { x: "5", y: null }, data: { label: "API" } },
        { id: "b", type: "manual", position: { x: 1, y: 2 } },
        { id: "c", type: "desconocido", position: { x: 0, y: 0 } },
        { sin: "id" },
      ],
      edges: [{ source: "a", target: "b" }],
    })
    expect(g.nodes.map((n) => n.type)).toEqual(["http_request", "human_task", "note"])
    expect(g.nodes[0]?.position).toEqual({ x: 5, y: 0 })
    expect(g.edges).toEqual([{ id: "e_0", source: "a", target: "b" }])
    expect(parseFlowJson(null)).toEqual({ nodes: [], edges: [] })
  })

  it("cada tipo de nodo tiene datos por defecto", () => {
    for (const t of NODE_TYPES) expect(defaultData(t).label).toBeTruthy()
  })

  it("validateFlow detecta inicio faltante, datos inválidos y ramas de condición sin conectar", () => {
    const graph: FlowGraph = {
      nodes: [
        { id: "c", type: "condition", position: { x: 0, y: 0 }, data: { label: "¿OK?", expression: "", trueLabel: "Sí", falseLabel: "No" } },
        { id: "h", type: "http_request", position: { x: 0, y: 0 }, data: { label: "Llamar", method: "GET", url: "ftp://x", timeoutSeconds: 30 } },
      ],
      edges: [{ id: "e", source: "c", target: "h", sourceHandle: "true" }],
    }
    const msgs = validateFlow(graph).map((i) => `${i.level}:${i.message}`)
    expect(msgs).toContain("error:El flujo necesita un nodo de inicio")
    expect(msgs).toContain("error:¿OK?: Falta la expresión")
    expect(msgs).toContain("error:Llamar: Debe empezar por http:// o https://")
    expect(msgs).toContain("warning:¿OK?: conecta las dos ramas (Sí y No)")
  })

  it("un flujo completo no tiene incidencias", () => {
    const graph: FlowGraph = {
      nodes: [
        { id: "s", type: "start", position: { x: 0, y: 0 }, data: defaultData("start") },
        { id: "c", type: "condition", position: { x: 0, y: 0 }, data: { ...defaultData("condition"), expression: "input.ok" } },
        { id: "t", type: "human_task", position: { x: 0, y: 0 }, data: defaultData("human_task") },
        { id: "e", type: "end", position: { x: 0, y: 0 }, data: defaultData("end") },
        { id: "n", type: "note", position: { x: 0, y: 0 }, data: { label: "Nota", text: "sin conexiones" } },
      ],
      edges: [
        { id: "1", source: "s", target: "c" },
        { id: "2", source: "c", target: "t", sourceHandle: "true" },
        { id: "3", source: "c", target: "e", sourceHandle: "false" },
        { id: "4", source: "t", target: "e" },
      ],
    }
    expect(validateFlow(graph)).toEqual([])
  })
})
