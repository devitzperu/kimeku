// Kimeku: aplica el tema guardado antes del primer pintado (evita el parpadeo).
// Se carga como script clásico y bloqueante desde index.html; la CSP prohíbe scripts inline.
// Debe coincidir con src/lib/theme.tsx (clave "kimeku-theme", valores light | dark | system).
;(function () {
  try {
    var stored = localStorage.getItem("kimeku-theme")
    var pref = stored === "light" || stored === "dark" ? stored : "system"
    var dark = pref === "dark" || (pref === "system" && window.matchMedia("(prefers-color-scheme: dark)").matches)
    var root = document.documentElement
    root.classList.toggle("dark", dark)
    root.style.colorScheme = dark ? "dark" : "light"
  } catch (e) {
    /* almacenamiento no disponible: se usa el tema claro */
  }
})()
