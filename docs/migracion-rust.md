# Migración de Kimeku a Rust — notas de revisión

> Revisión del repositorio en la versión **v0.1.3** (17-12-2026). Documento de trabajo: verificar contra el código antes de actuar, puede haber cambiado.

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
2. `/api/files/*` entrega cualquier archivo subido a cualquier usuario autenticado, incluido CLIENT; no comprueba pertenencia.
3. Registro abierto: el primer usuario es ADMIN y el resto VIEWER.
4. Token del webhook de flows comparado con `!==` (no en tiempo constante) y aceptado en query string; sin token configurado, cualquiera crea ejecuciones.
5. Estado en memoria del proceso (índice Orama, suscriptores SSE, cron): obliga a una sola instancia.

## 4. Consideraciones para la migración

### Arquitectura
- **Backend:** Axum + Tokio + SQLx sobre Postgres, con migraciones versionadas (`sqlx migrate`) desde el día 1. Primer paso: convertir el schema Prisma actual en la migración inicial.
- **Frontend:** es el 60–70 % del código (React, shadcn, Milkdown, xyflow, dnd-kit). Mantenerlo como SPA o Next.js estático que consume la API en Rust, en vez de reescribirlo en Leptos/Dioxus. La lógica de las *Server Actions* pasa a endpoints REST, ampliando `/api/v1` y su OpenAPI (`utoipa`).
- **Distribución:** binario único con el frontend embebido (`rust-embed`); sin `npm i -g`, `postinstall` ni `prisma generate` en runtime. Mantener `kimeku init/doctor/start` con `clap`.

### Compatibilidad y migración de datos
- IDs `cuid`: conservarlos (como `String` o con `cuid2`).
- Contraseñas y API keys en bcrypt (coste 10): el crate `bcrypt` las verifica igual.
- Formato cifrado `enc:v1:` (AES-256-GCM, IV de 12 bytes): replicarlo exacto con `aes-gcm` para leer los tokens OAuth existentes.
- Sesiones JWT de next-auth (JWE): forzar nuevo login o escribir un puente.
- RRULE de todos: tests de paridad entre `rrule.js` y el crate `rrule`.
- Columnas JSON (`ProcessVersion.data`, nodos/aristas y triggers de flows): tipos `serde` estrictos y validados; hoy se guardan con `as never`.

### Rediseños a aprovechar
- **Motor de flows:** cola en Postgres (`FOR UPDATE SKIP LOCKED`) con workers Tokio, ejecución nodo a nodo sobre `FlowNodeExecution`, reintentos y nodos `WAITING_INPUT` para pasos humanos.
- **Estado compartido:** Postgres `LISTEN/NOTIFY` para SSE, scheduler con `pg_advisory_lock` para el cron, Tantivy o `pg_trgm` para búsqueda → varias instancias posibles.
- **Corregir desde el inicio** los riesgos 2, 3 y 4: permisos por adjunto, registro por invitación/configurable, comparación de tokens en tiempo constante.
- **IA:** si era la idea original de "doc-ia", diseñarla como módulo (posiblemente `.ee`).
- **Tests de contrato:** antes de migrar, escribir tests contra la API actual usando la spec OpenAPI, para verificar paridad.

### Orden sugerido
1. Migraciones SQL y modelos
2. Auth y API keys
3. CRUD de procesos, bitácora e historial
4. Todos y alarmas
5. Integración Git y webhooks
6. Portal SSE
7. Motor de flows
8. Binario único con frontend embebido
