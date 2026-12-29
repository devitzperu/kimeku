/**
 * Paso de una ejecución (historial): estado, iniciar/terminar/omitir con notas, comentarios
 * y adjuntos. Los pasos de procesos que la persona no puede ver llegan titulados
 * «(sin acceso)» y se muestran deshabilitados.
 */
import * as React from "react"
import { CheckCircle2, Loader2, Lock, MessageSquare, Paperclip, Play, SkipForward } from "lucide-react"
import { HIDDEN_STEP_TITLE, type HistorialStep, type StepOp } from "@/api/historial"
import type { UploadedFile } from "@/components/shared/file-upload"
import { FileUpload } from "@/components/shared/file-upload"
import { AttachmentList } from "@/components/work/attachments"
import { fmtDate, StatusBadge } from "@/components/work/common"
import { Button } from "@/components/ui/button"
import { Textarea } from "@/components/ui/textarea"
import { cn } from "@/lib/utils"

export interface StepCardProps {
  step: HistorialStep
  index: number
  /** La persona puede avanzar pasos (dueño EDITOR+ o ADMIN) y la ejecución está abierta. */
  canAct: boolean
  /** Puede comentar y adjuntar (EDITOR+). */
  canComment: boolean
  pendingOp?: StepOp | null
  /** Devuelven `false` si la acción falló (se conserva lo escrito). */
  onTransition: (op: StepOp, notes: string) => Promise<boolean | void> | void
  onComment: (content: string) => Promise<boolean | void> | void
  onAttach: (fileIds: string[]) => Promise<boolean | void> | void
}

export function isHiddenStep(step: HistorialStep): boolean {
  return step.processTitle === HIDDEN_STEP_TITLE
}

/** Acciones disponibles según el estado del paso (igual que el servidor). */
export function stepActions(status: string): StepOp[] {
  if (status === "PENDING") return ["start", "skip"]
  if (status === "IN_PROGRESS") return ["finish", "skip"]
  return []
}

const OP_LABEL: Record<StepOp, string> = { start: "Iniciar", finish: "Terminar", skip: "Omitir" }
const OP_ICON = { start: Play, finish: CheckCircle2, skip: SkipForward }

export function StepCard({ step, index, canAct, canComment, pendingOp, onTransition, onComment, onAttach }: StepCardProps) {
  const hidden = isHiddenStep(step)
  const [notes, setNotes] = React.useState("")
  const [comment, setComment] = React.useState("")
  const [files, setFiles] = React.useState<UploadedFile[]>([])
  const [showExtras, setShowExtras] = React.useState(false)
  const id = React.useId()
  const actions = hidden || !canAct ? [] : stepActions(step.status)

  return (
    <li
      className={cn(
        "rounded-lg border border-border bg-elevated p-4",
        step.status === "IN_PROGRESS" && "border-info/50",
        hidden && "opacity-60",
      )}
      aria-label={`Paso ${index + 1}: ${step.processTitle}`}
      data-hidden={hidden || undefined}
      data-status={step.status}
    >
      <div className="flex flex-wrap items-center gap-2">
        <span className="font-mono text-[11px] text-fg-subtle">{String(index + 1).padStart(2, "0")}</span>
        {hidden && <Lock className="h-3.5 w-3.5 text-fg-subtle" aria-label="Sin acceso" />}
        <span className={cn("text-sm font-medium", hidden && "italic text-fg-muted")}>{step.processTitle}</span>
        <StatusBadge status={step.status} />
        <span className="ml-auto font-mono text-[10px] text-fg-subtle">
          {step.startedAt && `inicio ${fmtDate(step.startedAt, "dd/MM HH:mm")}`}
          {step.finishedAt && ` · fin ${fmtDate(step.finishedAt, "dd/MM HH:mm")}`}
        </span>
      </div>

      {step.notes && <p className="mt-2 whitespace-pre-wrap rounded-sm border-l-2 border-border-strong bg-muted/40 px-2 py-1.5 text-xs">{step.notes}</p>}

      {actions.length > 0 && (
        <div className="mt-3 space-y-2">
          <Textarea
            id={`${id}-notes`}
            aria-label={`Notas del paso ${index + 1}`}
            value={notes}
            onChange={(e) => setNotes(e.target.value)}
            placeholder="Notas (opcional): qué se hizo, resultados, incidencias…"
            className="min-h-[56px] text-sm"
            maxLength={10_000}
          />
          <div className="flex flex-wrap gap-2">
            {actions.map((op) => {
              const Icon = OP_ICON[op]
              return (
                <Button
                  key={op}
                  size="sm"
                  variant={op === "skip" ? "outline" : "default"}
                  disabled={Boolean(pendingOp)}
                  onClick={async () => {
                    if ((await onTransition(op, notes)) !== false) setNotes("")
                  }}
                >
                  {pendingOp === op ? <Loader2 className="h-3.5 w-3.5 animate-spin" aria-hidden /> : <Icon className="h-3.5 w-3.5" aria-hidden />}
                  {OP_LABEL[op]}
                </Button>
              )
            })}
          </div>
        </div>
      )}

      {!hidden && (
        <div className="mt-3 space-y-3">
          <Button variant="ghost" size="sm" className="-ml-2 h-7 text-xs" aria-expanded={showExtras} onClick={() => setShowExtras((v) => !v)}>
            <MessageSquare className="h-3 w-3" aria-hidden />
            {step.comments.length} comentario(s)
            <Paperclip className="ml-2 h-3 w-3" aria-hidden />
            {step.attachments.length} adjunto(s)
          </Button>
          {showExtras && (
            <div className="space-y-4 border-t border-border pt-3">
              {step.comments.length > 0 && (
                <ul className="space-y-2" aria-label="Comentarios">
                  {step.comments.map((c) => (
                    <li key={c.id} className="text-sm">
                      <span className="font-medium">{c.authorName ?? "—"}</span>
                      <span className="ml-2 font-mono text-[10px] text-fg-subtle">{fmtDate(c.createdAt)}</span>
                      <p className="whitespace-pre-wrap text-fg-muted">{c.content}</p>
                    </li>
                  ))}
                </ul>
              )}
              {canComment && (
                <form
                  className="flex gap-2"
                  onSubmit={async (e) => {
                    e.preventDefault()
                    if (!comment.trim()) return
                    if ((await onComment(comment.trim())) !== false) setComment("")
                  }}
                >
                  <Textarea aria-label="Nuevo comentario" value={comment} onChange={(e) => setComment(e.target.value)} className="min-h-[40px] text-sm" maxLength={5000} />
                  <Button type="submit" size="sm" variant="outline" disabled={!comment.trim()}>
                    Comentar
                  </Button>
                </form>
              )}
              <AttachmentList items={step.attachments} />
              {canComment && (
                <div className="space-y-2">
                  <FileUpload files={files} onFilesChange={setFiles} />
                  {files.length > 0 && (
                    <Button
                      size="sm"
                      onClick={async () => {
                        if ((await onAttach(files.map((f) => f.id))) !== false) setFiles([])
                      }}
                    >
                      Adjuntar {files.length} archivo(s) al paso
                    </Button>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </li>
  )
}
