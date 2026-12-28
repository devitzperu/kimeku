/**
 * Registro del service worker (`/sw.js`, solo push; no cachea nada).
 * Se registra desde un módulo, no desde un script inline (la CSP lo prohíbe).
 */
export function registerServiceWorker(): void {
  if (!("serviceWorker" in navigator) || !import.meta.env.PROD) return
  window.addEventListener("load", () => {
    navigator.serviceWorker.register("/sw.js", { scope: "/" }).catch((err: unknown) => {
      console.warn("[kimeku] no se pudo registrar el service worker", err)
    })
  })
}

/** Mensajes que el SW envía a las pestañas abiertas cuando llega un push. */
export type SwMessage = { type: "todo-alarm"; title: string; body: string; todoId: string | null }

export function onServiceWorkerMessage(handler: (msg: SwMessage) => void): () => void {
  if (!("serviceWorker" in navigator)) return () => {}
  const listener = (e: MessageEvent) => {
    const d = e.data as Partial<SwMessage> | null
    if (d && d.type === "todo-alarm") handler({ type: "todo-alarm", title: d.title ?? "Kimeku", body: d.body ?? "", todoId: d.todoId ?? null })
  }
  navigator.serviceWorker.addEventListener("message", listener)
  return () => navigator.serviceWorker.removeEventListener("message", listener)
}

/** Sonidos de la PWA (copiados de la v0.1: public/sounds). */
export function playSound(name: "bell" | "pop"): void {
  const src = name === "bell" ? "/sounds/bell.wav" : "/sounds/pop.mp3"
  const audio = new Audio(src)
  audio.volume = 0.6
  void audio.play().catch(() => {
    /* el navegador bloquea el audio sin interacción previa */
  })
}
