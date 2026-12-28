import { afterEach, beforeEach, describe, expect, it, type Mock, vi } from "vitest"
import { setCsrfToken } from "@/api/client"
import { getPushState, subscribePush, unsubscribePush, urlBase64ToUint8Array } from "./push"

type Call = { method: string; path: string; body: unknown }

function json(status: number, body: unknown) {
  return new Response(body === null ? null : JSON.stringify(body), { status, headers: { "Content-Type": "application/json" } })
}

describe("notificaciones push", () => {
  let calls: Call[]
  let vapid: { enabled: boolean; publicKey: string | null }
  type FakeSub = { endpoint: string; unsubscribe: Mock<() => Promise<boolean>>; toJSON: () => unknown }
  let current: FakeSub | null
  let subscribe: Mock<(opts: PushSubscriptionOptionsInit) => Promise<FakeSub>>
  let register: Mock<(url: string, opts: RegistrationOptions) => Promise<unknown>>
  let permission: NotificationPermission

  beforeEach(() => {
    calls = []
    current = null
    permission = "granted"
    vapid = { enabled: true, publicKey: "BEl62iUYgUivxIkv69yViEuiBIa-Ib9-SkvMeAtA3LFgDzkrxZJjSgSnfckjBJuBkr3qBUYIHBQFLXYp5Nksh8U" }
    setCsrfToken("tok")
    const makeSub = () => {
      const sub: FakeSub = {
        endpoint: "https://push.example/abc",
        unsubscribe: vi.fn<() => Promise<boolean>>(async () => {
          current = null
          return true
        }),
        toJSON: () => ({ endpoint: "https://push.example/abc", expirationTime: null, keys: { p256dh: "p256", auth: "authk" } }),
      }
      current = sub
      return sub
    }
    subscribe = vi.fn<(opts: PushSubscriptionOptionsInit) => Promise<FakeSub>>(async () => makeSub())
    const pushManager = { getSubscription: vi.fn<() => Promise<FakeSub | null>>(async () => current), subscribe }
    const registration = { pushManager }
    let registered = false
    register = vi.fn<(url: string, opts: RegistrationOptions) => Promise<unknown>>(async () => {
      registered = true
      return registration
    })
    vi.stubGlobal("PushManager", function PushManager() {})
    const NotificationStub = Object.defineProperty(function Notification() {}, "permission", { get: () => permission })
    vi.stubGlobal("Notification", Object.assign(NotificationStub, { requestPermission: vi.fn<() => Promise<NotificationPermission>>(async () => permission) }))
    Object.defineProperty(navigator, "serviceWorker", {
      configurable: true,
      value: {
        getRegistration: vi.fn<() => Promise<unknown>>(async () => (registered ? registration : undefined)),
        register,
      },
    })
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const req = input instanceof Request ? input : new Request(input, init)
        const path = new URL(req.url).pathname
        const text = req.method === "GET" ? "" : await req.clone().text()
        calls.push({ method: req.method, path, body: text ? JSON.parse(text) : null })
        if (path === "/api/push/vapid-public-key") return json(200, vapid)
        if (path === "/api/push/subscriptions" && req.method === "POST") return json(201, { id: "s1" })
        if (path === "/api/push/subscriptions" && req.method === "DELETE") return new Response(null, { status: 204 })
        return json(404, { error: { code: "not_found", message: "No encontrado" } })
      }),
    )
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    Reflect.deleteProperty(navigator, "serviceWorker")
  })

  it("convierte la clave VAPID base64url a bytes", () => {
    expect(Array.from(urlBase64ToUint8Array("AQID_-8"))).toEqual([1, 2, 3, 255, 239])
  })

  it("se suscribe: clave VAPID → permiso → PushManager → POST /api/push/subscriptions", async () => {
    expect(await getPushState()).toBe("unsubscribed")
    await subscribePush()
    expect(register).toHaveBeenCalledWith("/sw.js", { scope: "/" })
    expect(subscribe).toHaveBeenCalledWith({ userVisibleOnly: true, applicationServerKey: expect.any(Uint8Array) })
    expect(calls.map((c) => `${c.method} ${c.path}`)).toEqual(["GET /api/push/vapid-public-key", "POST /api/push/subscriptions"])
    expect(calls[1]?.body).toMatchObject({ endpoint: "https://push.example/abc", keys: { p256dh: "p256", auth: "authk" } })
    expect(await getPushState()).toBe("subscribed")
  })

  it("se da de baja con DELETE y unsubscribe()", async () => {
    await subscribePush()
    const sub = current
    await unsubscribePush()
    expect(calls.at(-1)).toEqual({ method: "DELETE", path: "/api/push/subscriptions", body: { endpoint: "https://push.example/abc" } })
    expect(sub?.unsubscribe).toHaveBeenCalled()
    expect(await getPushState()).toBe("unsubscribed")
  })

  it("si el servidor no tiene push configurado, no pide permiso ni se suscribe", async () => {
    vapid = { enabled: false, publicKey: null }
    await expect(subscribePush()).rejects.toMatchObject({ reason: "disabled" })
    expect(subscribe).not.toHaveBeenCalled()
  })

  it("permiso denegado: error claro y sin suscripción", async () => {
    permission = "denied"
    await expect(subscribePush()).rejects.toMatchObject({ reason: "denied" })
    expect(subscribe).not.toHaveBeenCalled()
    expect(await getPushState()).toBe("denied")
  })

  it("si el servidor rechaza la suscripción, se deshace en el navegador", async () => {
    vi.mocked(fetch).mockImplementation(async (input) => {
      const req = input as Request
      const path = new URL(req.url).pathname
      if (path === "/api/push/vapid-public-key") return json(200, vapid)
      return json(400, { error: { code: "bad_request", message: "endpoint no permitido" } })
    })
    await expect(subscribePush()).rejects.toThrow("endpoint no permitido")
    expect(current).toBeNull()
  })
})
