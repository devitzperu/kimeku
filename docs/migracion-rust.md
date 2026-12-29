# Migración de Kimeku a Rust — notas de revisión

> Revisión del repositorio en la versión **v0.1.3** (17-12-2026). Documento de trabajo: verificar contra el código antes de actuar, puede haber cambiado.

> Plan de trabajo: [`plan-migracion-rust.md`](./plan-migracion-rust.md) · README de la 0.2: [`README.md`](../README.md) · Seguridad: [`seguridad.md`](./seguridad.md)

> **Estado (28-12-2026).** La versión en Rust es la **0.2.0** (no la 1.0), solo para Linux, distribuida como binario por npm y con PostgreSQL 18+ (recomendado 19). Ya están implementados el backend (`crates/`: procesos, bitácora, historial, todos, portal, búsqueda, flows con motor de ejecución, integración Git, archivos, `activity_log`), el CLI de administración y las migraciones SQL (`migrations/`), y se hizo una revisión de seguridad con sus correcciones. En curso: el frontend React (`web/`) y el paquete npm. **Sin migración desde la v0.1 (decisión del 28-12-2026):** la 0.2 empieza desde cero, no es compatible con la 0.1.x (sin `/api/v1`, bcrypt, API keys `dia_`, `enc:v1:` ni ids `cuid`) y `kimeku migrate-from-v0` se descartó; las notas de compatibilidad de este documento quedan solo como contexto histórico. Los riesgos de la sección 3 están corregidos en la 0.2 (ver [`seguridad.md`](./seguridad.md)). Este documento describe la v0.1.3 y no se actualiza.

## 1. Estado actual

- Publicado en npm como `@devitzperu/kimeku` (v0.1.3), con CLI `kimeku init | doctor | start | help`.
- Stack: Next.js 16 (standalone), React 19, Prisma 6 + Postgres, next-auth v5 beta, Tailwind v4, shadcn/ui.
- ~20.700 líneas TS/TSX, 30 modelos Prisma.
- Sin tests, sin CI, sin carpeta de migraciones de base de datos.
- Licencia Sustainable Use + Enterprise para archivos `.ee.`; hoy no existe ningún archivo `.ee.`.
- Restos del nombre anterior **"doc-ia"** (`prisma/schema.prisma`, `src/lib/openapi.ts`, `src/app/docs/route.ts`) y "AI-powered" en la ayuda del CLI, pero no hay código de IA.

## 2. Funcionalidades

| Módulo | Qué hace | Estado |
|---|---|---|
| Procesos | Árbol jerárquico, Markdown, versiones (`ProcessVersion`), bloques de código, áreas/clientes/tags | Completo |
| Vinculación Git | OAuth GitHub/GitLab, repo por proceso, webhooks de push con HMAC, tokens cifrados AES-256-GCM | Completo |
| Bitácora | Registros versionados, ligados a procesos, adjuntos | Completo |
| Historial | Ejecución de procesos paso a paso, estados, comentarios, adjuntos, timeline | Completo |
| Todos | RRULE, alarmas Web Push (VAPID), eventos de transición con motivo, vista de equipo, pomodoro, visibilidad para cliente | Completo |
| Flows | Editor visual (@xyflow), disparo por webhook | **Solo editor**: no hay motor de ejecución; el webhook deja un `FlowExecution` en `PENDING` |
| Portal cliente | Rol `CLIENT`, vista filtrada en `/portal`, SSE en tiempo real | Completo |
| Organización | Áreas con miembros, organigrama, vistas líder/equipo | Completo |
| Búsqueda | Cmd+K con Orama en memoria (stemmer español) o `pg_trgm` | Completo |
| API pública | `/api/v1/*` con API keys (bcrypt) y scopes, OpenAPI, docs en `/docs` | Parcial (sin todos ni clientes) |
| Auth | Credenciales + OAuth; roles ADMIN/EDITOR/VIEWER/CLIENT | Completo |
| Otros | PWA, uploads, cron interno en el CLI para alarmas | Completo |

## 3. Riesgos detectados en la versión actual

1. `kimeku start` ejecuta `prisma db push --accept-data-loss` en cada arranque (`bin/kimeku.js`). Sin migraciones, un cambio de schema puede borrar datos.
2. **Pertenencia débil en archivos y registros** (detalle en la sección 5): `/api/files/*` entrega cualquier archivo a cualquier usuario interno; al rol CLIENT solo lo frena el middleware (`proxy.ts`). Además, los adjuntos se guardan con una ruta que manda el navegador y los SVG se sirven en línea.
3. Registro abierto: el primer usuario es ADMIN y el resto VIEWER.
4. Token del webhook de flows comparado con `!==` (no en tiempo constante) y aceptado en query string; sin token configurado, cualquiera crea ejecuciones.
5. Estado en memoria del proceso (índice Orama, suscriptores SSE, cron): obliga a una sola instancia.

## 4. Consideraciones para la migración

### Arquitectura
- **Backend:** Axum + Tokio + SQLx sobre Postgres, con migraciones versionadas (`sqlx migrate`) desde el día 1. Primer paso: convertir el schema Prisma actual en la migración inicial.
- **Frontend:** es el 60–70 % del código (React, shadcn, Milkdown, xyflow, dnd-kit). Mantenerlo en React y no reescribirlo en Leptos/Dioxus. La lógica de las *Server Actions* pasa a endpoints REST, ampliando `/api/v1` y su OpenAPI (`utoipa`).
- **Distribución:** binario único con el frontend embebido (`rust-embed`); sin `npm i -g`, `postinstall` ni `prisma generate` en runtime. Mantener `kimeku init/doctor/start` con `clap`.

### Frontend: React + Vite con Bun en lugar de Next.js + pnpm
Recomendado, con este alcance:
- **Bun como gestor de paquetes y para correr scripts** (`bun install`, `bun run dev`, `bun test`). Instala mucho más rápido que pnpm y simplifica la configuración (desaparecen `.npmrc` con `node-linker=hoisted` y `pnpm-workspace.yaml`).
- **React SPA con Vite**, no Next.js. Con el backend en Rust ya no hacen falta SSR, Server Actions ni el middleware de Next. El build son archivos estáticos que se embeben en el binario, así que **Bun no corre en producción**: solo en desarrollo y en CI. Eso evita depender de la compatibilidad de Next.js con el runtime de Bun, que es la parte menos madura.
- Router y datos: TanStack Router + TanStack Query (o React Router). Cliente tipado generado desde el OpenAPI del backend (`openapi-typescript` + `openapi-fetch`), para que front y back compartan contrato.
- Cuidados:
  - Fijar la versión de Bun en CI (`packageManager` en `package.json` o `.bun-version`) y versionar `bun.lock`.
  - Los paquetes con scripts de instalación se habilitan en `trustedDependencies` (equivale al `onlyBuiltDependencies` actual). Al salir Prisma y `sharp` del front, casi no quedan.
  - Milkdown, xyflow, dnd-kit, Radix y shadcn son JS puro: no se esperan problemas, pero conviene una prueba rápida de build antes de decidir.
  - El service worker de la PWA y Web Push se mantienen igual; solo cambia quién sirve `sw.js` (el binario Rust).

### Compatibilidad y migración de datos

> **Descartado (28-12-2026).** La 0.2 no migra datos ni mantiene compatibilidad con la 0.1.x; lo siguiente era la propuesta original.

- IDs `cuid`: conservarlos (como `String` o con `cuid2`).
- Contraseñas y API keys en bcrypt (coste 10): el crate `bcrypt` las verifica igual.
- Formato cifrado `enc:v1:` (AES-256-GCM, IV de 12 bytes): replicarlo exacto con `aes-gcm` para leer los tokens OAuth existentes.
- Sesiones JWT de next-auth (JWE): forzar nuevo login o escribir un puente.
- RRULE de todos: tests de paridad entre `rrule.js` y el crate `rrule`.
- Columnas JSON (`ProcessVersion.data`, nodos/aristas y triggers de flows): tipos `serde` estrictos y validados; hoy se guardan con `as never`.

### Rediseños a aprovechar
- **Motor de flows:** cola en Postgres (`FOR UPDATE SKIP LOCKED`) con workers Tokio, ejecución nodo a nodo sobre `FlowNodeExecution`, reintentos y nodos `WAITING_INPUT` para pasos humanos.
- **Estado compartido:** Postgres `LISTEN/NOTIFY` para SSE, scheduler con `pg_advisory_lock` para el cron, Tantivy o `pg_trgm` para búsqueda → varias instancias posibles.
- **Corregir desde el inicio** los riesgos 2, 3 y 4: modelo de pertenencia de la sección 5, registro por invitación/configurable, comparación de tokens en tiempo constante.
- **IA:** agentes guía que acompañan en actividades y flujos, previstos para después de la 1.0 (ver "Visión" en `plan-migracion-rust.md`). En la 1.0 basta con dejar los datos y la API preparados.
- **Tests de contrato:** antes de migrar, escribir tests contra la API actual usando la spec OpenAPI, para verificar paridad.

## 5. Pertenencia y permisos

### 5.1 Cómo funciona hoy
Los permisos se deciden casi solo por **rango de rol global** (`ADMIN > EDITOR > VIEWER`, más `CLIENT` aparte), en `src/lib/auth-helpers.ts`. Las áreas, los clientes y el organigrama existen como datos, pero **casi no se usan para decidir acceso**.

| Recurso | Quién ve | Quién modifica | Observación |
|---|---|---|---|
| Procesos | Todo usuario interno | Cualquier EDITOR | Las áreas no limitan nada |
| Bitácora | Todo usuario interno | Cualquier EDITOR edita la de otro; ADMIN borra | Hay `userId` de autor, pero no se comprueba al editar |
| Historial | Todo usuario interno | Cualquier EDITOR inicia/termina pasos de cualquiera | `addStepComment` y `attachToStep` solo piden sesión (`requireAuth`), no rol |
| Todos | Dueño, y sus superiores en el organigrama (lectura) | Solo el dueño | Es el único recurso con pertenencia real |
| Portal | CLIENT ve los todos con `visibleToClient` de su `clientId` | — | Bien filtrado en las consultas |
| Archivos | Cualquier sesión que conozca la ruta | — | Ver abajo |
| API keys | Heredan el rol del usuario más scopes | — | Correcto |

Problemas concretos:
1. **Archivos sin dueño.** `/api/upload` guarda en disco y devuelve una ruta; no crea ningún registro. `/api/files/*` solo comprueba que haya sesión: no mira a qué proceso, bitácora o paso pertenece el archivo.
2. **El rol CLIENT queda fuera solo por el middleware** (`proxy.ts` → `authorized` en `src/lib/auth.config.ts`), no en el handler. Si el middleware se salta (justo el tipo de CVE parcheado en v0.1.3, GHSA-26hh-7cqf-hhc6), un CLIENT lee cualquier archivo.
3. **Server Actions con solo `requireAuth`.** Las Server Actions se invocan por ID desde cualquier página, incluida `/portal`, así que probablemente un CLIENT puede llamar a `addStepComment` o `attachToStep` sobre cualquier paso de historial. No lo verifiqué en ejecución.
4. **Adjuntos con ruta elegida por el navegador.** Las validaciones (`src/lib/validations/bitacora.ts`, `process.ts`) aceptan `path` como texto libre. Un usuario puede adjuntar a su bitácora la ruta de un archivo que subió otra persona, o una ruta inventada.
5. **SVG servido en línea.** Se aceptan `image/svg+xml` y se sirven con ese `Content-Type`, sin `Content-Disposition: attachment` ni CSP. Un SVG con script se ejecuta en el mismo origen que la app: XSS almacenado.
6. **Archivos huérfanos.** Si el formulario no se guarda, el archivo queda en disco para siempre; nada lo limpia.

### 5.2 Propuesta para la versión en Rust

**a) Un solo punto de decisión de permisos**
- Módulo `authz` con una función central: `can(principal, action, resource) -> Result<(), Forbidden>`.
- `principal` = usuario o API key (id, rol, `client_id`, áreas, scopes). `resource` = tipo + id + datos de pertenencia (dueño, áreas, clientes, padre).
- Se llama **en cada handler**, a través de un extractor de Axum. El middleware solo autentica; nunca autoriza.
- Matriz de permisos (rol × acción × recurso) escrita como tabla y cubierta con tests: cada fila es un caso que debe pasar o fallar.

**b) Pertenencia explícita en cada tabla**
- `created_by` / `owner_id` en procesos, bitácoras, historiales, flows y archivos.
- Las **áreas como alcance real** (opcional por instalación): un proceso con áreas solo lo ven sus miembros y los ADMIN; uno sin áreas lo ve toda la organización.
- Reglas de edición: el autor y los ADMIN editan su bitácora; un EDITOR del área del proceso edita el proceso; quien ejecuta un historial, o su superior en el organigrama, avanza sus pasos.
- `org_id` en todas las tablas desde el día 1, aunque al principio haya una sola organización: deja la puerta abierta a un SaaS multi-tenant sin otra migración grande.

**c) Archivos como entidad**
- Tabla `files`: `id` (UUID), `uploaded_by`, `storage_key`, `sha256`, `size`, `mime` (detectado por contenido con `infer`, no por lo que diga el navegador), `status` (`pending` | `attached`), `created_at`.
- `POST /files` devuelve un `file_id`, no una ruta. Al guardar una bitácora o proceso se envía el `file_id`, y el backend comprueba que `uploaded_by == principal` y que siga en `pending` antes de pasarlo a `attached` y vincularlo.
- `GET /files/{id}`: busca el recurso padre (proceso, bitácora o paso de historial) y aplica `can(principal, Read, padre)`. Para CLIENT, solo si el padre está compartido con su cliente.
- Descarga con `Content-Disposition: attachment` para todo lo que no sea imagen rasterizada o PDF, y cabeceras `X-Content-Type-Options: nosniff` y `Content-Security-Policy: sandbox`. Los SVG se descargan, o se sanean antes de mostrarse.
- Opcional: URLs firmadas de corta duración (HMAC con expiración) para incrustar imágenes sin exponer la sesión, y para poder pasar a almacenamiento S3/R2 más adelante.
- Tarea programada que borra los `pending` de más de 24 h.
- ~~Migración: recorrer `Attachment.path`, crear una fila en `files` por cada archivo existente y asignar `uploaded_by` a partir del dueño del recurso padre.~~ (descartado: sin migración desde la v0.1).

**d) Portal cliente con alcance forzado**
- Toda consulta hecha por un CLIENT pasa por un repositorio que añade `client_id = $principal.client_id` obligatoriamente; no depende de que cada handler lo recuerde.
- Los clientes no tienen acceso a ningún endpoint interno: rutas separadas (`/portal/api/*`) con su propio extractor.

**e) Defensa en profundidad (opcional)**
- Row Level Security de Postgres con `SET LOCAL app.user_id` / `app.client_id` por transacción, como segunda barrera si un handler olvida filtrar.
- Registro de auditoría: quién vio o descargó qué archivo, cambios de rol, de áreas y de visibilidad para clientes.

## 6. Orden sugerido
1. Migraciones SQL y modelos (con `org_id` y columnas de pertenencia)
2. Auth, API keys y el módulo `authz` con su matriz de tests
3. CRUD de procesos, bitácora e historial
4. Todos y alarmas
5. Integración Git y webhooks
6. Portal SSE
7. Motor de flows
8. Binario único con el frontend (build de Vite con Bun) embebido
