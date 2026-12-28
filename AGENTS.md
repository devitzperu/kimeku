# Kimeku v0.2 — guía para agentes

- Backend en Rust (workspace `crates/`), frontend React en `web/` (Bun + Vite + TypeScript 7).
- Convenciones obligatorias: `docs/desarrollo-v0.2.md`. Seguridad: `docs/seguridad.md`.
- Solo Linux; PostgreSQL 18 mínimo, 19 recomendado.
- La 0.2 es un comienzo desde cero: no añadir código de compatibilidad con la 0.1.x.
- Antes de terminar: `cargo fmt --all`, `cargo clippy --workspace --all-targets --features kimeku-server/test-support -- -D warnings`, tests con `KIMEKU_TEST_DATABASE_URL`, y `cd web && bun run check`.
