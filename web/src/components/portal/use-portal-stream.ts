import * as React from "react"
import { useQueryClient } from "@tanstack/react-query"
import { applyDelete, applyUpsert, connectPortalStream, defaultDeps, type PortalTodo, type StreamDeps, type StreamStatus } from "./portal-stream"

export const portalTodosKey = ["portal", "todos"] as const
export const portalProcessesKey = ["portal", "processes"] as const

/** Mantiene la lista de actividades del portal al día con el stream SSE. */
export function usePortalStream(deps: StreamDeps = defaultDeps): { status: StreamStatus; retryInMs?: number } {
  const qc = useQueryClient()
  const unsupported = typeof EventSource === "undefined" && deps === defaultDeps
  const [state, setState] = React.useState<{ status: StreamStatus; retryInMs?: number }>({ status: unsupported ? "closed" : "connecting" })
  React.useEffect(() => {
    if (unsupported) return
    return connectPortalStream(
      {
        onUpsert: (todo) => {
          qc.setQueryData<PortalTodo[]>(portalTodosKey, (list) => applyUpsert(list, todo))
          qc.setQueryData(["portal", "todo", todo.id], todo)
        },
        onDelete: (id) => {
          qc.setQueryData<PortalTodo[]>(portalTodosKey, (list) => applyDelete(list, id))
          qc.removeQueries({ queryKey: ["portal", "todo", id] })
        },
        onResync: () => void qc.invalidateQueries({ queryKey: ["portal"] }),
        onStatus: (status, retryInMs) => setState({ status, retryInMs }),
      },
      deps,
    )
  }, [qc, deps, unsupported])
  return state
}
