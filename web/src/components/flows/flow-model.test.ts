import { describe, expect, it } from "vitest"
import { defaultData, fromServerGraph, looksLikeCron, NODE_TYPES, REDACTED, toFlowJson, toServerGraph, validateFlow, validateNodeData, type FlowGraph, type HeaderRow } from "./flow-model"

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

  it("cada tipo de nodo tiene datos por defecto", () => {
    for (const t of NODE_TYPES) expect(defaultData(t).label).toBeTruthy()
  })

  it("validateFlow detecta inicio faltante, datos inválidos y ramas de condición sin conectar", () => {
    const graph: FlowGraph = {
      nodes: [
        { id: "c", type: "condition", position: { x: 0, y: 0 }, data: { label: "¿OK?", path: "", op: "eq", value: "1", trueLabel: "Sí", falseLabel: "No" } },
        { id: "h", type: "http_request", position: { x: 0, y: 0 }, data: { label: "Llamar", method: "GET", url: "ftp://x", timeoutSecs: 30 } },
      ],
      edges: [{ id: "e", source: "c", target: "h", sourceHandle: "true" }],
    }
    const msgs = validateFlow(graph).map((i) => `${i.level}:${i.message}`)
    expect(msgs).toContain("error:El flujo necesita un nodo de inicio")
    expect(msgs).toContain("error:¿OK?: Falta el dato a comparar")
    expect(msgs).toContain("error:Llamar: Debe empezar por http:// o https://")
    expect(msgs).toContain("warning:¿OK?: conecta las dos ramas (Sí y No)")
  })

  it("un flujo completo no tiene incidencias", () => {
    const graph: FlowGraph = {
      nodes: [
        { id: "s", type: "start", position: { x: 0, y: 0 }, data: defaultData("start") },
        { id: "c", type: "condition", position: { x: 0, y: 0 }, data: { ...defaultData("condition"), path: "input.ok", op: "exists" } },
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

  it("convierte al formato estricto del servidor (triggers, sourceHandle solo en condiciones, JSON)", () => {
    const graph: FlowGraph = {
      nodes: [
        { id: "s", type: "start", position: { x: 0, y: 0 }, data: { label: "Inicio", trigger: "schedule", schedules: [{ expression: " 0  9 * * 1", timezone: "America/Lima" }, { expression: "@daily", timezone: "" }] } },
        { id: "v", type: "set", position: { x: 0, y: 0 }, data: { label: "Datos", assignments: [{ key: "total", value: "10" }, { key: "nombre", value: "{{input.n}}" }] } },
        { id: "c", type: "condition", position: { x: 0, y: 0 }, data: { label: "¿Mucho?", path: "vars.total", op: "gt", value: "5" } },
        { id: "e", type: "end", position: { x: 0, y: 0 }, data: { label: "Fin", output: '{"ok": true}' } },
      ],
      edges: [
        { id: "1", source: "s", target: "v", sourceHandle: "out" },
        { id: "2", source: "v", target: "c", sourceHandle: "out" },
        { id: "3", source: "c", target: "e", sourceHandle: "true", label: "Sí" },
      ],
    }
    const out = toServerGraph(graph)
    expect(out.triggers).toEqual([
      { type: "cron", config: { expression: "0 9 * * 1", timezone: "America/Lima" } },
      { type: "cron", config: { expression: "@daily", timezone: "UTC" } },
    ])
    expect(out.nodes[0]).toEqual({ id: "s", type: "start", position: { x: 0, y: 0 }, data: { label: "Inicio" } })
    expect(out.nodes[1]?.data).toEqual({ label: "Datos", values: { total: 10, nombre: "{{input.n}}" } })
    expect(out.nodes[2]?.data).toMatchObject({ path: "vars.total", op: "gt", value: 5 })
    expect(out.nodes[3]?.data).toEqual({ label: "Fin", output: { ok: true } })
    expect(out.edges).toEqual([
      { id: "1", source: "s", target: "v" },
      { id: "2", source: "v", target: "c" },
      { id: "3", source: "c", target: "e", sourceHandle: "true", label: "Sí" },
    ])
    // Ida y vuelta: el editor recupera los mismos datos.
    const back = fromServerGraph(out)
    expect(back.nodes[0]?.data).toMatchObject({
      trigger: "schedule",
      schedules: [
        { expression: "0 9 * * 1", timezone: "America/Lima" },
        { expression: "@daily", timezone: "UTC" },
      ],
    })
    expect(back.nodes[1]?.data.assignments).toEqual([{ key: "total", value: "10" }, { key: "nombre", value: "{{input.n}}" }])
  })

  it("cabeceras secretas: llegan ocultas, se reenvía el marcador para conservarlas y se reemplazan con un valor nuevo", () => {
    const server = {
      nodes: [
        { id: "s", type: "start", position: { x: 0, y: 0 }, data: {} },
        {
          id: "h",
          type: "http_request",
          position: { x: 0, y: 0 },
          data: { method: "POST", url: "https://api.x.com", headers: { Authorization: REDACTED, "X-Env": REDACTED }, secretHeaders: ["Authorization", "X-Env"], timeoutSecs: 10 },
        },
        { id: "e", type: "end", position: { x: 0, y: 0 }, data: {} },
      ],
      edges: [],
      triggers: [{ type: "manual" }],
    }
    const ui = fromServerGraph(server)
    const headers = ui.nodes[1]?.data.headers as HeaderRow[]
    expect(headers).toEqual([
      { name: "Authorization", value: REDACTED, secret: true },
      { name: "X-Env", value: REDACTED, secret: true },
    ])
    // Sin tocar: se envía el marcador tal cual (el servidor conserva el valor cifrado) y nunca `secretHeaders`.
    const kept = toServerGraph(ui).nodes[1]?.data as Record<string, unknown>
    expect(kept.headers).toEqual({ Authorization: REDACTED, "X-Env": REDACTED })
    expect(kept).not.toHaveProperty("secretHeaders")
    // Reemplazar una: se envía el valor nuevo.
    ui.nodes[1]!.data.headers = [{ name: "Authorization", value: "Bearer nuevo" }, headers[1]!]
    expect((toServerGraph(ui).nodes[1]!.data as Record<string, unknown>).headers).toEqual({ Authorization: "Bearer nuevo", "X-Env": REDACTED })
  })
  it("valida las programaciones cron del inicio (5 campos, al menos una, máx. 10)", () => {
    const ok = validateNodeData("start", { label: "Inicio", trigger: "schedule", schedules: [{ expression: "*/15 9-18 * * 1-5", timezone: "UTC" }] })
    expect(ok).toEqual([])
    expect(validateNodeData("start", { label: "Inicio", trigger: "schedule", schedules: [] }).join(" ")).toMatch(/al menos una programación/)
    expect(validateNodeData("start", { label: "Inicio", trigger: "schedule", schedules: [{ expression: "* * * * * *", timezone: "UTC" }] }).join(" ")).toMatch(/5 campos/)
    const many = Array.from({ length: 11 }, (_, i) => ({ expression: `${i} * * * *`, timezone: "UTC" }))
    expect(validateNodeData("start", { label: "Inicio", trigger: "schedule", schedules: many }).join(" ")).toMatch(/Máximo 10/)
    expect(looksLikeCron("@hourly")).toBe(true)
    expect(looksLikeCron("@cada-rato")).toBe(false)
  })
})
