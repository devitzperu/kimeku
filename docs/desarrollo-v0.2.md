# Desarrollo de Kimeku 0.2 (Rust + React)

Guía de convenciones para quien trabaje en la nueva versión (personas y agentes).
La v0.1.x (Next.js) se retiró del repositorio el 28-12-2026; su código sigue en la rama `main` y en el historial de git. La 0.2 empieza desde cero.
La 0.2 empieza desde cero: **no es compatible con la 0.1.x ni migra sus datos** (decisión del 28-12-2026). No añadir código de compatibilidad (formatos `bcrypt`, `dia_`, `enc:v1:`, ids `cuid`, rutas `/api/v1`): el código de la v0.1 es solo referencia de funcionalidad.

## Estructura

```
Cargo.toml                 workspace
migrations/                SQL (sqlx), embebidas en el binario (versionadas en git)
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
- Toolchain: Rust 1.101 (`rust-toolchain.toml`), Bun 1.5. Frontend: React 19.3, Vite 8, TypeScript 7, Tailwind 4, `@xyflow/react` 13.

## Reglas del backend
1. **Autorización en cada handler** con `kimeku_authz::can(&principal, action, &resource)`. El extractor `Auth` solo autentica. Nunca confiar en el frontend ni en el middleware.
2. **Filtrar por `org_id`** en todas las consultas. Para `CLIENT`, filtrar además por su `client_id` en la propia consulta SQL.
3. **Trazabilidad**: todo cambio de procesos, flows, bitácora, historial, todos, archivos, usuarios o permisos llama a `activity::record` **en la misma transacción** que el cambio. Los cambios de jerarquía y orden también (`moved`, `reordered`).
4. **Versiones**: procesos, bitácora y flows guardan una instantánea completa en su tabla `*_versions` antes de cada cambio de contenido.
5. **SQL**: solo consultas parametrizadas (`sqlx::query(...).bind(...)`). Sin SQL dinámico salvo con `QueryBuilder` y nombres de columna de una lista fija.
6. **Errores**: devolver `AppError`. Los errores internos se registran en el log y nunca se envían al cliente. Un recurso de otra organización o no visible responde **404** (no 403), para no revelar que existe.
7. **Secretos**: nunca en logs ni en respuestas (salvo los que se muestran una sola vez al crearlos: API keys, tokens de webhooks). Comparación de tokens con `kimeku_core::crypto::ct_eq`.
8. **OpenAPI**: cada handler lleva `#[utoipa::path(...)]` con `tag`, cuerpos y respuestas; los tipos de entrada y salida derivan `ToSchema`. El `operationId` sale del nombre de la función: si se repite en otro módulo, `openapi::normalize` lo convierte en `<tag>_<nombre>`, así que preferir nombres únicos. Tras cambiar la API, regenerar el cliente del frontend (ver *Frontend*).
9. **Validación** de entradas en el servidor: longitudes máximas, enums, ids existentes y de la misma organización.
10. **Tareas programadas**: usar `jobs::with_advisory_lock` para que con varias instancias solo corra una.
11. **Transacciones**: cerrar cada transacción explícitamente con `finish_tx(tx, resultado)` (`domain::flows::store::finish_tx`): commit si es `Ok`, rollback si es `Err`. Obligatorio en las que toman `FOR UPDATE`; no depender de soltar la `Transaction`. Autorizar **antes** de bloquear filas.

## Migraciones
- Archivos `migrations/<AAAAMMDDHHMMSS>_<nombre>.sql`; nunca editar una migración ya publicada, crear una nueva. Excepción: hasta publicar la 0.2.0 no hay instalaciones, así que las migraciones aún se pueden editar (p. ej. la inicial); tras editarlas, recrea tu base de desarrollo.
- El `.gitignore` de la v0.1 ignora `*.sql`; `migrations/*.sql` tiene una excepción explícita. Comprueba con `git status` que la migración nueva queda versionada.
- `sqlx::migrate!` las incrusta al compilar `kimeku-core`; su `build.rs` (`cargo:rerun-if-changed=../../migrations`) fuerza la recompilación cuando cambian.
- Se aplican con `kimeku db migrate` o `kimeku start --migrate`; `kimeku db status` las lista.

## Convenciones de la API
- Rutas bajo `/api`, en inglés y plural: `/api/processes`, `/api/processes/{id}/versions`.
- JSON en `camelCase` (`#[serde(rename_all = "camelCase")]`).
- Listas paginadas con `?limit=&cursor=` cuando puedan crecer (por defecto 50, máximo 200).
- Fechas en RFC 3339 (UTC).
- Códigos: 200/201/204; 400 validación; 401 sin sesión; 403 sin permiso (`forbidden`) o CSRF inválido (`csrf_invalid`); 404 no existe o no visible; 409 conflicto.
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

## Frontend (`web/`)
```bash
cd web
bun install
bun run dev        # Vite en modo desarrollo
bun run gen:api    # kimeku openapi > web/openapi.json + tipos en src/api/schema.d.ts
bun run check      # typecheck + lint (oxlint) + tests (vitest) + build + check-dist
```
- `kimeku openapi` (comando oculto) imprime la especificación sin base de datos; `gen:api` lo ejecuta con `cargo run -q -p kimeku-cli -- openapi`. Versiona `web/openapi.json` y `src/api/schema.d.ts` junto con el cambio de la API.
- `web/dist` se incrusta en el binario (`rust-embed`): compila el frontend (`bun run build`) antes de `cargo build` para que el binario lo incluya.
- `scripts/check-dist.ts` verifica que el build cumple la CSP del servidor (sin scripts en línea ni recursos externos).

## Calidad
```bash
cargo fmt --all
cargo clippy --workspace --all-targets --features kimeku-server/test-support -- -D warnings
KIMEKU_TEST_DATABASE_URL=... cargo test --workspace --features kimeku-server/test-support
(cd web && bun run check)
```
