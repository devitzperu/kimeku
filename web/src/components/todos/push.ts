/**
 * Notificaciones push de alarmas de actividades.
 *
 * 1. Registra (o reutiliza) el service worker `/sw.js`.
 * 2. Pide `GET /api/push/vapid-public-key`.
 * 3. Pide permiso de notificaciones y se suscribe con `PushManager`.
 * 4. Envía la suscripción a `POST /api/push/subscriptions`.
 * Para darse de baja: `DELETE /api/push/subscriptions` con el `endpoint` y `unsubscribe()`.
 */
import { api, unwrap } from "@/api/client"

export type PushState = "unsupported" | "disabled" | "denied" | "subscribed" | "unsubscribed"

export function pushSupported(): boolean {
  return typeof window !== "undefined" && "serviceWorker" in navigator && "PushManager" in window && "Notification" in window
}

/** Clave VAPID en base64url → bytes (lo que espera `applicationServerKey`). */
export function urlBase64ToUint8Array(base64: string): Uint8Array<ArrayBuffer> {
  const padding = "=".repeat((4 - (base64.length % 4)) % 4)
  const b64 = (base64 + padding).replace(/-/g, "+").replace(/_/g, "/")
  const raw = atob(b64)
  const out = new Uint8Array(new ArrayBuffer(raw.length))
  for (let i = 0; i < raw.length; i++) out[i] = raw.charCodeAt(i)
  return out
}

async function registration(): Promise<ServiceWorkerRegistration> {
  const existing = await navigator.serviceWorker.getRegistration("/")
  return existing ?? (await navigator.serviceWorker.register("/sw.js", { scope: "/" }))
}

export async function getPushState(): Promise<PushState> {
  if (!pushSupported()) return "unsupported"
  if (Notification.permission === "denied") return "denied"
  const reg = await navigator.serviceWorker.getRegistration("/")
  const sub = reg ? await reg.pushManager.getSubscription() : null
  return sub ? "subscribed" : "unsubscribed"
}

export class PushError extends Error {
  readonly reason: "unsupported" | "disabled" | "denied"
  constructor(reason: PushError["reason"], message: string) {
    super(message)
    this.name = "PushError"
    this.reason = reason
  }
}

export async function subscribePush(): Promise<PushSubscription> {
  if (!pushSupported()) throw new PushError("unsupported", "Este navegador no admite notificaciones push")
  const vapid = await unwrap(api.GET("/api/push/vapid-public-key"))
  if (!vapid.enabled || !vapid.publicKey) {
    throw new PushError("disabled", "Las notificaciones push no están configuradas en el servidor")
  }
  const permission = await Notification.requestPermission()
  if (permission !== "granted") {
    throw new PushError("denied", "Permiso de notificaciones denegado. Actívalo en la configuración del navegador.")
  }
  const reg = await registration()
  const sub =
    (await reg.pushManager.getSubscription()) ??
    (await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: urlBase64ToUint8Array(vapid.publicKey) }))
  const json = sub.toJSON()
  const keys = json.keys ?? {}
  if (!json.endpoint || !keys.p256dh || !keys.auth) {
    await sub.unsubscribe().catch(() => {})
    throw new Error("La suscripción del navegador no es válida")
  }
  try {
    await unwrap(
      api.POST("/api/push/subscriptions", {
        body: {
          endpoint: json.endpoint,
          expirationTime: json.expirationTime ?? null,
          keys: { p256dh: keys.p256dh, auth: keys.auth },
          userAgent: navigator.userAgent.slice(0, 500),
        },
      }),
    )
  } catch (err) {
    // Sin registro en el servidor la suscripción no sirve: la deshacemos.
    await sub.unsubscribe().catch(() => {})
    throw err
  }
  return sub
}

export async function unsubscribePush(): Promise<void> {
  if (!pushSupported()) return
  const reg = await navigator.serviceWorker.getRegistration("/")
  const sub = reg ? await reg.pushManager.getSubscription() : null
  if (!sub) return
  await unwrap(api.DELETE("/api/push/subscriptions", { body: { endpoint: sub.endpoint } }))
  await sub.unsubscribe()
}
