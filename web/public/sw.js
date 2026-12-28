// Kimeku service worker: solo notificaciones push.
// No hay manejador "fetch": no se cachea nada (ni la app ni las respuestas de /api).

self.addEventListener("install", () => {
  self.skipWaiting()
})

self.addEventListener("activate", (event) => {
  event.waitUntil(self.clients.claim())
})

/** Solo ids con caracteres seguros, para no construir URLs arbitrarias. */
function safeTodoId(value) {
  return typeof value === "string" && /^[A-Za-z0-9_-]{1,64}$/.test(value) ? value : null
}

self.addEventListener("push", (event) => {
  let data = {}
  try {
    data = event.data ? event.data.json() : {}
  } catch {
    data = { title: "Kimeku", body: event.data ? event.data.text() : "" }
  }
  const title = typeof data.title === "string" && data.title ? data.title : "Kimeku"
  const body = typeof data.body === "string" ? data.body : ""
  const todoId = safeTodoId(data.todoId)
  const options = {
    body,
    icon: "/icons/icon-192.png",
    badge: "/icons/icon-192.png",
    data: { todoId },
    tag: todoId ? `todo-${todoId}` : undefined,
    renotify: Boolean(todoId),
  }
  event.waitUntil(
    Promise.all([
      self.registration.showNotification(title, options),
      self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((clients) => {
        for (const c of clients) c.postMessage({ type: "todo-alarm", title, body, todoId })
      }),
    ]),
  )
})

self.addEventListener("notificationclick", (event) => {
  event.notification.close()
  const todoId = safeTodoId(event.notification.data && event.notification.data.todoId)
  const url = todoId ? `/todos/${todoId}` : "/todos"
  event.waitUntil(
    self.clients.matchAll({ type: "window", includeUncontrolled: true }).then((clients) => {
      for (const c of clients) {
        if ("focus" in c) {
          if ("navigate" in c) c.navigate(url)
          return c.focus()
        }
      }
      return self.clients.openWindow(url)
    }),
  )
})
