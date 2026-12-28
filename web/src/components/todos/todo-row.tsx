import { Link } from "@tanstack/react-router"
import { AlarmClock, Building, Circle, CircleCheck, CircleDot, CircleSlash, Layers, MoreHorizontal, Pencil, Repeat, Trash2 } from "lucide-react"
import { TagChip } from "@/components/admin/color-picker"
import { relativeTime } from "@/components/admin/format"
import { Badge } from "@/components/ui/badge"
import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { cn, formatDateTime } from "@/lib/utils"
import { describeRRule } from "./recurrence"
import { availableTransitions, isOverdue, PRIORITY_LABEL, PRIORITY_VARIANT, statusMeta, type Todo, TRANSITIONS, type TransitionAction } from "./todo-meta"

const STATUS_ICON = { PENDING: Circle, IN_PROGRESS: CircleDot, COMPLETED: CircleCheck, CANCELLED: CircleSlash } as const

export function TodoRow({
  todo,
  canEdit,
  onTransition,
  onEdit,
  onDelete,
  showOwner,
}: {
  todo: Todo
  canEdit: boolean
  onTransition?: (todo: Todo, action: TransitionAction) => void
  onEdit?: (todo: Todo) => void
  onDelete?: (todo: Todo) => void
  showOwner?: boolean
}) {
  const Icon = STATUS_ICON[todo.status as keyof typeof STATUS_ICON] ?? Circle
  const done = todo.status === "COMPLETED" || todo.status === "CANCELLED"
  const overdue = isOverdue(todo)
  const transitions = canEdit ? availableTransitions(todo.status) : []
  const quick: TransitionAction | null = todo.status === "COMPLETED" || todo.status === "CANCELLED" ? null : "complete"

  return (
    <li className="group flex items-start gap-3 rounded-md border border-border bg-elevated px-3 py-2.5 transition-colors hover:border-border-strong">
      <button
        type="button"
        disabled={!canEdit || !quick || !onTransition}
        onClick={() => quick && onTransition?.(todo, quick)}
        aria-label={quick ? `Completar «${todo.title}»` : statusMeta(todo.status).label}
        className={cn("mt-0.5 shrink-0 text-fg-muted enabled:hover:text-success", todo.status === "COMPLETED" && "text-success")}
      >
        <Icon className="h-4.5 w-4.5" aria-hidden />
      </button>
      <div className="min-w-0 flex-1 space-y-1">
        <div className="flex flex-wrap items-center gap-2">
          <Link to="/todos/$id" params={{ id: todo.id }} className={cn("text-sm font-medium hover:underline", done && "text-fg-muted line-through")}>
            {todo.title}
          </Link>
          <Badge variant={statusMeta(todo.status).variant}>{statusMeta(todo.status).label}</Badge>
          {todo.priority > 0 && <Badge variant={PRIORITY_VARIANT[todo.priority] ?? "default"}>{PRIORITY_LABEL[todo.priority]}</Badge>}
        </div>
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-fg-muted">
          {todo.dueAt && (
            <time dateTime={todo.dueAt} title={formatDateTime(todo.dueAt)} className={cn(overdue && "font-medium text-danger")}>
              {overdue ? "Venció " : "Vence "}
              {relativeTime(todo.dueAt)}
            </time>
          )}
          {todo.alarmAt && (
            <span className="inline-flex items-center gap-1" title={`Alarma: ${formatDateTime(todo.alarmAt)}`}>
              <AlarmClock className="h-3 w-3" aria-hidden />
              <span className="sr-only">Alarma</span>
              {formatDateTime(todo.alarmAt)}
            </span>
          )}
          {todo.rrule && (
            <span className="inline-flex items-center gap-1" title={describeRRule(todo.rrule)}>
              <Repeat className="h-3 w-3" aria-hidden />
              {describeRRule(todo.rrule)}
            </span>
          )}
          {todo.processId && (
            <span className="inline-flex items-center gap-1">
              <Layers className="h-3 w-3" aria-hidden />
              {todo.processTitle ?? "Proceso"}
            </span>
          )}
          {todo.visibleToClient && (
            <span className="inline-flex items-center gap-1 text-accent">
              <Building className="h-3 w-3" aria-hidden />
              {todo.clientName ?? "Cliente"}
            </span>
          )}
          {showOwner && <span>· {todo.ownerName}</span>}
          {todo.tags.map((t) => (
            <TagChip key={t.id} name={t.name} color={t.color} />
          ))}
        </div>
      </div>
      {canEdit && (onEdit || onDelete || transitions.length > 0) && (
        <DropdownMenu>
          <DropdownMenuTrigger asChild>
            <Button variant="ghost" size="icon-sm" aria-label={`Acciones de «${todo.title}»`}>
              <MoreHorizontal aria-hidden />
            </Button>
          </DropdownMenuTrigger>
          <DropdownMenuContent align="end">
            {transitions.map((a) => (
              <DropdownMenuItem key={a} onSelect={() => onTransition?.(todo, a)}>
                {TRANSITIONS[a].label}
              </DropdownMenuItem>
            ))}
            {(onEdit || onDelete) && transitions.length > 0 && <DropdownMenuSeparator />}
            {onEdit && (
              <DropdownMenuItem onSelect={() => onEdit(todo)}>
                <Pencil aria-hidden /> Editar
              </DropdownMenuItem>
            )}
            {onDelete && (
              <DropdownMenuItem onSelect={() => onDelete(todo)} className="text-danger">
                <Trash2 aria-hidden /> Eliminar
              </DropdownMenuItem>
            )}
          </DropdownMenuContent>
        </DropdownMenu>
      )}
    </li>
  )
}
