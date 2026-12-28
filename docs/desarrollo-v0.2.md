# Desarrollo de Kimeku 0.2 (Rust + React)

Guía de convenciones para quien trabaje en la nueva versión (personas y agentes).
La v0.1.x (Next.js) sigue en `src/`, `prisma/` y `bin/` hasta alcanzar paridad; **no se modifica**.

## Estructura

```
Cargo.toml                 workspace
migrations/                SQL (sqlx), embebidas en el binario
crates/
  kimeku-core/             configuración, BD + validación de requisitos, cripto, contraseñas
  kimeku-authz/            permisos: función pura `can(principal, action, resource)`
  kimeku-server/           API REST (Axum), auth, trazabilidad, tareas programadas, frontend embebido
    src/routes/<módulo>.rs   un archivo por módulo, cada uno con `pub fn router()`
    src/jobs/<tarea>.rs      una tarea programada por archivo, cada una con `pub fn spawn(state)`
  kimeku-cli/              binario `kimeku` (servidor + administración)
web/                       frontend React + Vite (Bun); `web/dist` se embebe en el binario
```

## Plataforma y requisitos
- **Solo Linux** por ahora (Ubuntu es la plataforma principal).
- **PostgreSQL ≥ 18** (recomendado 19). Extensiones: `citext`, `pg_trgm`, `unaccent`, siempre en su versión más reciente (`kimeku_core::db::migrate` las actualiza).
- Toolchain: Rust 1.101 (`rust-toolchain.toml`), Bun 1.5.

## Reglas del backend
1. **Autorización en cada handler** con `kimeku_authz::can(&principal, action, &resource)`. El extractor `Auth` solo autentica. Nunca confiar en el frontend ni en el middleware.
2. **Filtrar por `org_id`** en todas las consultas. Para `CLIENT`, filtrar además por su `client_id` en la propia consulta SQL.
3. **Trazabilidad**: todo cambio de procesos, flows, bitácora, historial, todos, archivos, usuarios o permisos llama a `activity::record` **en la misma transacción** que el cambio. Los cambios de jerarquía y orden también (`moved`, `reordered`).
4. **Versiones**: procesos, bitácora y flows guardan una instantánea completa en su tabla `*_versions` antes de cada cambio de contenido.
5. **SQL**: solo consultas parametrizadas (`sqlx::query(...).bind(...)`). Sin SQL dinámico salvo con `QueryBuilder` y nombres de columna de una lista fija.
6. **Errores**: devolver `AppError`. Los errores internos se registran en el log y nunca se envían al cliente. Un recurso de otra organización o no visible responde **404** (no 403), para no revelar que existe.
7. **Secretos**: nunca en logs ni en respuestas (salvo los que se muestran una sola vez al crearlos: API keys, tokens de webhooks). Comparación de tokens con `kimeku_core::crypto::ct_eq`.
8. **OpenAPI**: cada handler lleva `#[utoipa::path(...)]` con `tag`, cuerpos y respuestas; los tipos de entrada y salida derivan `ToSchema`. El frontend genera su cliente desde `/api/openapi.json`.
9. **Validación** de entradas en el servidor: longitudes máximas, enums, ids existentes y de la misma organización.
10. **Tareas programadas**: usar `jobs::with_advisory_lock` para que con varias instancias solo corra una.

## Convenciones de la API
- Rutas bajo `/api`, en inglés y plural: `/api/processes`, `/api/processes/{id}/versions`.
- JSON en `camelCase` (`#[serde(rename_all = "camelCase")]`).
- Listas paginadas con `?limit=&cursor=` cuando puedan crecer (por defecto 50, máximo 200).
- Fechas en RFC 3339 (UTC).
- Códigos: 200/201/204; 400 validación; 401 sin sesión; 403 sin permiso o CSRF inválido; 404 no existe o no visible; 409 conflicto.
- Peticiones con cookie que modifican datos exigen `X-CSRF-Token` (lo devuelve `GET /api/auth/me`).

## Tests
- Unitarios junto al código; de integración en `crates/kimeku-server/tests/<módulo>.rs`.
- Los de integración usan `kimeku_server::test_support` y una BD real:
  ```bash
  export KIMEKU_TEST_DATABASE_URL=postgresql://postgres@127.0.0.1:5433/postgres
  cargo test --workspace --features kimeku-server/test-support
  ```
  Cada test crea su propia base aislada.
- Cada módulo prueba como mínimo: acceso anónimo (401), otro rol sin permiso (403/404), otra organización (404), `CLIENT` (solo lo compartido) y el registro en `activity_log`.

## Calidad
```bash
cargo fmt --all
cargo clippy --workspace --all-targets --features kimeku-server/test-support -- -D warnings
cargo test --workspace --features kimeku-server/test-support
```
