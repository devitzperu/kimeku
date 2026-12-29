// Inicializa la referencia de la API (sin scripts en línea: CSP `script-src 'self'`).
window.Scalar.createApiReference('#app', {
  url: '/api/openapi.json',
  telemetry: false,
  withDefaultFonts: false,
})
