//! Flows: definición (grafo validado), versiones, cola de ejecución y motor.
//!
//! - [`cron`]: disparadores cron (validación y próximas ocurrencias).
//! - [`graph`]: formato de nodos/aristas (compatible con `@xyflow/react`) y validación.
//! - [`template`]: plantillas `{{ camino }}` (sin expresiones ni evaluación de código).
//! - [`ssrf`]: peticiones HTTP salientes con protección SSRF.
//! - [`store`]: acceso a datos compartido (carga + autorización, snapshot de versión, encolar).
//! - [`secrets`]: cifrado y ocultación de valores de cabeceras de `http_request`.
//! - [`limiter`]: límites de frecuencia y deduplicación en memoria.
//! - [`diff`]: diferencias entre versiones.
//! - [`engine`]: motor que ejecuta nodo a nodo con lease y trazabilidad.

/// Expresión SQL que formatea un `timestamptz` como RFC 3339 en UTC (para `concat!`).
macro_rules! ts {
    ($col:literal) => {
        concat!(
            "to_char(",
            $col,
            " AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.US\"Z\"')"
        )
    };
}
pub(crate) use ts;

pub mod cron;
pub mod diff;
pub mod engine;
pub mod graph;
pub mod limiter;
pub mod secrets;
pub mod ssrf;
pub mod store;
pub mod template;
