import { act, render, screen } from "@testing-library/react"
import userEvent from "@testing-library/user-event"
import { afterEach, describe, expect, it, vi } from "vitest"
import { THEME_STORAGE_KEY, ThemeProvider, useTheme } from "./theme"

function Probe() {
  const { theme, resolvedTheme, setTheme } = useTheme()
  return (
    <div>
      <span data-testid="pref">{theme}</span>
      <span data-testid="resolved">{resolvedTheme}</span>
      <button type="button" onClick={() => setTheme("dark")}>oscuro</button>
      <button type="button" onClick={() => setTheme("light")}>claro</button>
      <button type="button" onClick={() => setTheme("system")}>sistema</button>
    </div>
  )
}

type Listener = (e: { matches: boolean }) => void
function mockSystem(dark: boolean) {
  const listeners: Listener[] = []
  const mql = {
    matches: dark,
    media: "(prefers-color-scheme: dark)",
    addEventListener: (_: string, l: Listener) => listeners.push(l),
    removeEventListener: () => {},
  }
  vi.spyOn(window, "matchMedia").mockImplementation(() => mql as unknown as MediaQueryList)
  return {
    set(next: boolean) {
      mql.matches = next
      for (const l of listeners) l({ matches: next })
    },
  }
}

describe("ThemeProvider", () => {
  afterEach(() => {
    vi.restoreAllMocks()
    document.documentElement.classList.remove("dark")
  })

  it("por defecto sigue al sistema y aplica la clase .dark", () => {
    const sys = mockSystem(true)
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    )
    expect(screen.getByTestId("pref")).toHaveTextContent("system")
    expect(screen.getByTestId("resolved")).toHaveTextContent("dark")
    expect(document.documentElement).toHaveClass("dark")
    act(() => sys.set(false))
    expect(document.documentElement).not.toHaveClass("dark")
    expect(document.documentElement.style.colorScheme).toBe("light")
  })

  it("guarda la preferencia y cambia la clase del documento", async () => {
    mockSystem(false)
    const user = userEvent.setup()
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    )
    await user.click(screen.getByText("oscuro"))
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("dark")
    expect(document.documentElement).toHaveClass("dark")
    await user.click(screen.getByText("claro"))
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBe("light")
    expect(document.documentElement).not.toHaveClass("dark")
    await user.click(screen.getByText("sistema"))
    expect(localStorage.getItem(THEME_STORAGE_KEY)).toBeNull()
  })

  it("lee la preferencia guardada al iniciar (misma clave que public/theme-init.js)", () => {
    mockSystem(false)
    localStorage.setItem(THEME_STORAGE_KEY, "dark")
    render(
      <ThemeProvider>
        <Probe />
      </ThemeProvider>,
    )
    expect(screen.getByTestId("pref")).toHaveTextContent("dark")
    expect(document.documentElement).toHaveClass("dark")
  })
})

describe("public/theme-init.js", () => {
  afterEach(() => {
    vi.restoreAllMocks()
    document.documentElement.classList.remove("dark")
  })

  it("aplica el tema guardado antes de montar React", async () => {
    const { default: source } = await import("../../public/theme-init.js?raw")
    mockSystem(false)
    localStorage.setItem(THEME_STORAGE_KEY, "dark")
    // Se ejecuta tal cual lo cargaría el navegador (script clásico).
    const script = document.createElement("script")
    script.textContent = source
    document.head.appendChild(script)
    expect(document.documentElement).toHaveClass("dark")
    script.remove()
  })
})
