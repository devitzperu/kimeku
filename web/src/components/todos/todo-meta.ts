import type { Schemas } from "@/api/client"

export type Todo = Schemas["TodoView"]
export type TodoStatus = "PENDING" | "IN_PROGRESS" | "COMPLETED" | "CANCELLED"
export type TransitionAction = "start" | "pause" | "complete" | "reopen" | "cancel"

export const STATUS_META: Record<TodoStatus, { label: string; variant: "default" | "info" | "success" | "outline" }> = {
  PENDING: { label: "Pendiente", variant: "default" },
  IN_PROGRESS: { label: "En curso", variant: "info" },
  COMPLETED: { label: "Completada", variant: "success" },
  CANCELLED: { label: "Cancelada", variant: "outline" },
}

export function statusMeta(s: string) {
  return STATUS_META[s as TodoStatus] ?? { label: s, variant: "default" as const }
}

export const PRIORITY_LABEL = ["Normal", "Alta", "Urgente"] as const
export const PRIORITY_VARIANT = ["default", "warning", "danger"] as const

export const TRANSITIONS: Record<
  TransitionAction,
  { label: string; title: string; description: string; from: TodoStatus[]; destructive?: boolean }
> = {
  start: { label: "Iniciar", title: "Iniciar actividad", description: "Registra el inicio de esta actividad.", from: ["PENDING"] },
  pause: { label: "Pausar", title: "Pausar actividad", description: "Vuelve a dejarla pendiente.", from: ["IN_PROGRESS"] },
  complete: {
    label: "Completar",
    title: "Completar actividad",
    description: "Márcala como terminada. Si es recurrente se creará la siguiente ocurrencia.",
    from: ["PENDING", "IN_PROGRESS"],
  },
  reopen: { label: "Reabrir", title: "Reabrir actividad", description: "Vuelve a dejarla pendiente.", from: ["COMPLETED", "CANCELLED"] },
  cancel: {
    label: "Cancelar",
    title: "Cancelar actividad",
    description: "La actividad queda cancelada; podrás reabrirla después.",
    from: ["PENDING", "IN_PROGRESS"],
    destructive: true,
  },
}

export function availableTransitions(status: string): TransitionAction[] {
  return (Object.keys(TRANSITIONS) as TransitionAction[]).filter((a) => TRANSITIONS[a].from.includes(status as TodoStatus))
}

export const EVENT_LABEL: Record<string, string> = {
  CREATED: "creó la actividad",
  STARTED: "inició",
  PAUSED: "pausó",
  COMPLETED: "completó",
  REOPENED: "reabrió",
  CANCELLED: "canceló",
  UPDATED: "modificó",
}

export function isOverdue(t: Pick<Todo, "dueAt" | "status">, now = Date.now()): boolean {
  return Boolean(t.dueAt) && (t.status === "PENDING" || t.status === "IN_PROGRESS") && new Date(t.dueAt as string).getTime() < now
}
