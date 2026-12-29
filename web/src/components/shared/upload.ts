import { ApiError, apiFetch, type Schemas } from "@/api/client"

export type UploadedFile = Schemas["UploadedFile"]

/** URL para mostrar/descargar un archivo subido. */
export function fileUrl(id: string): string {
  return `/api/files/${encodeURIComponent(id)}`
}

/** Sube un archivo como multipart a `POST /api/files` y devuelve sus datos (incluido el id). */
export async function uploadFile(file: File, signal?: AbortSignal): Promise<UploadedFile> {
  const fd = new FormData()
  fd.set("file", file)
  const res = await apiFetch<UploadedFile>("/api/files", { method: "POST", body: fd, signal })
  if (!res || typeof res.id !== "string") throw new ApiError(500, "invalid_response", "Respuesta inesperada al subir")
  return res
}
