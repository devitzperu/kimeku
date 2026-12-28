# Plan para avanzar: Kimeku v1 en Rust

> Complementa a [`migracion-rust.md`](./migracion-rust.md) (diagnóstico y riesgos de la v0.1.3). Fecha: 28-12-2026.
> Las versiones de la sección 2 se consultaron ese día en crates.io, npm y static.rust-lang.org.

---

## 0. Visión (definida el 28-12-2026)

**Kimeku sirve para gestionar las actividades del día a día y de los proyectos de una empresa, con trazabilidad de cómo se organiza.** Centraliza la documentación del paso a paso de cada proceso y flujo, con su jerarquía y su orden, y registra cómo cambia todo eso con el tiempo. Así es más fácil compartir ideas dentro del equipo, y el conocimiento no depende de pocas personas. Además, sigue el código vinculado en los repositorios para que la documentación no se aleje de lo que realmente se ejecuta.

**Más adelante (después de la 1.0):** agentes guía que acompañan a cada persona en las actividades y flujos que realiza.

### Prioridades que se desprenden
1. **Trazabilidad completa** de procesos y flujos: qué cambió, quién, cuándo y por qué, incluidos los cambios de **jerarquía y orden**.
2. **Jerarquía y orden** de las actividades como algo central, no secundario.
3. **Actividades del día a día** (todos, historial de ejecuciones) ligadas a sus procesos.
4. **Código vinculado** (GitHub/GitLab) al día con la documentación.
5. *Baja prioridad:* funciones específicas para traspasar actividades de una persona a otra. Se beneficia de lo anterior, pero no tendrá desarrollo propio en la 1.0.

### Huecos de trazabilidad en la v0.1.3 (verificados en el código)
| Qué | Hoy | Para la v1 |
|---|---|---|
| Cambios de un **flow** | `updateFlow` sobrescribe nodos y aristas y solo incrementa `version`: **no queda historial**, el diseño anterior se pierde | Tabla `flow_versions` con una instantánea por versión, autor, nota y diff visual entre versiones |
| **Reordenar o mover** procesos | `reorderProcesses` y `moveProcess` cambian `order`/`parentId` sin dejar registro | Cada cambio de jerarquía u orden queda en el historial (evento con posición anterior y nueva) |
| **Ciclos** en la jerarquía | `moveProcess` los impide, pero `reorderProcesses` acepta un `parentId` sin comprobarlo | Validación única de la jerarquía en el backend, más una restricción en la BD |
| Versiones de procesos | Sí (`ProcessVersion`, con autor y nota) | Mantener, añadir diff entre versiones y "restaurar esta versión" |
| Versiones de bitácora | Sí, pero sin autor (`BitacoraVersion` no tiene `editedById`) | Añadir autor y nota |
| Línea de tiempo común | Cada entidad guarda su historia a su manera | Tabla única de eventos (`activity_log`: entidad, acción, actor, antes/después, motivo) que alimenta las líneas de tiempo, la auditoría y, más adelante, a los agentes |

### Cómo preparar la 1.0 para los agentes guía (sin construirlos todavía)
- Pasos de procesos y flows **estructurados** (tipo de paso, responsable, entradas y salidas esperadas, criterio de "terminado"), no solo Markdown libre: un agente necesita saber en qué paso está la persona y qué sigue.
- La tabla de eventos `activity_log`, como memoria de lo que pasó.
- **Toda acción disponible por API** con permisos por scope: el agente actuará como una cuenta de servicio con los mismos permisos de la persona a la que acompaña, nunca con más.
- Un hueco en el diseño (módulo `agents`, posiblemente `.ee`) y un tipo de nodo de flow reservado para "paso asistido".

---

## 1. Qué falta definir

### Decisiones tomadas (28-12-2026)
| Tema | Decisión |
|---|---|
| Versión | La siguiente versión es la **0.2.0** (todavía no la 1.0). Donde este plan dice "1.0" o "v1", léase "0.2" |
| Plataforma | **Solo Linux** por ahora (Ubuntu como principal). Windows y macOS quedan fuera |
| Instalación | **Binario distribuido por npm** (`npm install -g @devitzperu/kimeku`, al estilo n8n). Docker/imagen de contenedores se decide más adelante |
| PostgreSQL | **Mínimo 18, recomendado 19**, con extensiones en su versión más reciente. `kimeku setup`, `doctor` y `start` validan los requisitos y **no continúan** si falta algo |
| Enterprise (candidatas) | Agentes de IA y **trazabilidad de la ejecución de procesos** (ejecutar procesos como un orquestador tipo n8n, con registro de cada ejecución). Lista final por definir |
| Ejecución de procesos | Además de documentar, Kimeku **ejecuta** procesos/flows y registra cada ejecución paso a paso |
| Versiones de librerías | Usar siempre las últimas versiones estables; actualizar las que tengan versión mayor nueva (p. ej. `@xyflow/react` 13) |
| TypeScript | **TypeScript 7**, validando que las herramientas del frontend lo soporten |
| Secretos | `kimeku secrets generate` con 128 caracteres por defecto (512 bits); rotación con `--restart`; API keys por usuario/servicio con scopes |
| Ayuda del CLI | Cada comando con `-h`, `--help` y `kimeku help <comando>` |

Decisiones que conviene cerrar **antes de escribir código**, con mi recomendación para cada una.

### Producto
| # | Decisión | Opciones | Recomendación |
|---|---|---|---|
| D1 | ~~¿Por qué nace Kimeku?~~ | — | ✅ **Decidido**: ver sección 0 |
| D2 | ~~¿Qué papel tiene la IA?~~ | — | ✅ **Decidido**: agentes guía después de la 1.0; la 1.0 deja preparados los datos y la API (sección 0) |
| D3 | ¿Qué funciones son Enterprise (`.ee`)? | SSO (OIDC/SAML), auditoría, multi-organización, IA, almacenamiento S3, retención | Definir la lista ya: cambia la estructura de carpetas y la licencia |
| D4 | ¿Una organización por instalación o multi-tenant (SaaS)? | Single / multi | Single en v1.0, pero con `org_id` en todas las tablas desde el día 1 |
| D5 | Alcance de la v1.0 | Paridad con v0.1.3 / paridad + motor de flows / + funciones nuevas | **Paridad + trazabilidad completa (sección 0) + modelo de pertenencia + motor de flows básico**. Agentes guía y lo demás, v1.1+ |
| D6 | Funciones nuevas deseadas | — | Listarlas y priorizarlas (MoSCoW) antes de la fase 2 |

### Técnica
| # | Decisión | Opciones | Recomendación |
|---|---|---|---|
| T1 | Sesiones | Cookie con sesión en BD / JWT | Cookie `HttpOnly` + tabla `sessions` (se puede revocar, simple) |
| T2 | Proveedores de login | Credenciales, GitHub, GitLab, OIDC genérico | Credenciales + GitHub/GitLab en v1.0; OIDC genérico (Google, Microsoft, Keycloak) como `.ee` |
| T3 | Registro de usuarios | Abierto / por invitación / configurable | Por invitación por defecto; abierto solo con `KIMEKU_OPEN_SIGNUP=true` |
| T4 | Almacenamiento de archivos | Disco local / S3-compatible | Disco local en v1.0 detrás de `object_store` (S3/R2 sin reescribir) |
| T5 | Búsqueda | Tantivy embebido / `pg_trgm` / Postgres FTS | Postgres FTS + `pg_trgm` (cero estado en memoria, escala a varias instancias). Tantivy solo si falta calidad |
| T6 | Cola y tareas (alarmas, flows, limpieza) | `apalis` sobre Postgres / cola propia con `SKIP LOCKED` | `apalis` con backend Postgres; si se queda corto, cola propia |
| T7 | Tiempo real (portal) | SSE + `LISTEN/NOTIFY` / WebSockets | SSE + `LISTEN/NOTIFY` (igual que hoy para el front, pero multi-instancia) |
| T8 | Hash de contraseñas | Seguir con bcrypt / Argon2id | Argon2id para hashes nuevos; verificar bcrypt de la v0 y rehacer el hash al iniciar sesión |
| T9 | Hash de API keys | bcrypt (hoy) / SHA-256 | SHA-256: el token tiene alta entropía; bcrypt es lento sin aportar nada |
| T10 | Configuración | Solo `.env` / `kimeku.toml` + secretos aparte | `kimeku.toml` (no secreto) + `.env`/`secrets.env` con permisos `0600`; variables de entorno siempre ganan |
| T11 | Compatibilidad de la API `/api/v1` | Mantener / romper y publicar `/api/v2` | Mantener `/api/v1` (mismas rutas y formas) y añadir lo nuevo; las integraciones existentes siguen funcionando |
| T12 | Migración de datos desde v0.x | En la misma BD / exportar e importar | En la misma BD: la primera migración SQL parte del schema Prisma y lo transforma. `kimeku migrate-from-v0` con respaldo previo obligatorio |
| T13 | PostgreSQL mínimo | 14 (hoy) / 15 / 16 | Mínimo 15 (por `MERGE` y `NULLS NOT DISTINCT`), probado en 18. Confirmar la última mayor publicada antes del release |
| T14 | Idiomas de la interfaz | Solo español / es + en | Preparar i18n desde el inicio (las cadenas hoy están en español dentro del código) |

### Distribución y operación
| # | Decisión | Opciones | Recomendación |
|---|---|---|---|
| O1 | Cómo se instala | Binario de GitHub Releases / Docker / npm / script `curl \| sh` / Homebrew / Scoop | Binario + imagen Docker. **Mantener el paquete npm como envoltorio** que descarga el binario (como esbuild o Biome), para no romper `npm i -g @devitzperu/kimeku` |
| O2 | Plataformas | Linux x64/arm64, macOS arm64/x64, Windows x64 | Las cinco; Linux con `musl` (binario estático) |
| O3 | Versionado | Seguir 0.x / saltar a 1.0.0 | La versión en Rust es **1.0.0**; la 0.1.x queda en rama `legacy` con parches de seguridad por un tiempo definido |
| O4 | Telemetría | Ninguna / opcional anónima | Ninguna por defecto |
| O5 | Observabilidad | Logs / métricas / trazas | Logs JSON con `tracing`, `/healthz` y `/readyz`, métricas Prometheus opcionales |
| O6 | CI/CD | GitHub Actions | Tests, `clippy`, `cargo audit`/`cargo deny`, build multiplataforma y release firmado (checksums + firma) |

---

## 2. Versiones actuales y stack a utilizar

### 2.1 De dónde partimos (v0.1.3)
Next.js 16.2.6 · React 19.2.4 · Prisma 6.19 · next-auth 5.0.0-beta.31 · Tailwind 4 · TypeScript 5 · Zod 4 · pnpm · Node 20+ · PostgreSQL 14+.

### 2.2 Backend (Rust)
Toolchain: **Rust 1.101.0** estable (22-12-2026), edición 2024. Fijar en `rust-toolchain.toml`.

| Uso | Crate | Versión |
|---|---|---|
| Servidor HTTP | `axum` · `axum-extra` · `tower-http` | 0.8.9 · 0.12.7 · 0.7.1 |
| Runtime async | `tokio` | 1.55.1 |
| Base de datos y migraciones | `sqlx` (postgres, runtime tokio, rustls) | 0.9.1 |
| Serialización | `serde` · `serde_json` | 1.0.230 · 1.0.157 |
| OpenAPI | `utoipa` · `utoipa-axum` | 6.0.0 · 0.3.0 |
| Validación | `garde` (o `validator` 0.21.0) | 0.23.0 |
| CLI | `clap` · `dialoguer` · `indicatif` | 4.6.10 · 0.12.1 · 0.18.6 |
| Configuración | `figment` | 0.11.0 |
| Errores | `thiserror` · `anyhow` | 2.0.24 · 1.0.105 |
| Logs y trazas | `tracing` · `tracing-subscriber` | 0.1.45 · 0.3.24 |
| Contraseñas | `argon2` (+ `bcrypt` para verificar hashes de la v0) | 0.6.0 |
| Cifrado de tokens | `aes-gcm` | 0.11.1 |
| HMAC / hash | `hmac` · `sha2` · `base64` · `rand` | 0.13.0 · 0.11.3 · 0.23.1 · 0.10.5 |
| Cookies | `cookie` | 0.18.4 |
| OAuth / OIDC | `oauth2` · `openidconnect` | 5.0.0 · 4.1.0 |
| Cliente HTTP (GitHub/GitLab) | `reqwest` | 0.13.5 |
| Cola de tareas | `apalis` (backend Postgres) | 1.5.0 |
| Recurrencia (RRULE) | `rrule` | 0.14.0 ⚠️ |
| Web Push | `web-push` | 0.11.0 ⚠️ |
| Correo (invitaciones, recuperar contraseña) | `lettre` | 0.11.27 |
| Fechas | `jiff` (o `time` 0.3.55) | 1.1.1 |
| IDs | `uuid` (v7 para filas nuevas; se conservan los `cuid` existentes como texto) | 1.30.0 |
| Tipo real de archivo | `infer` | 0.22.0 |
| Almacenamiento | `object_store` | 0.14.3 |
| Frontend embebido | `rust-embed` | 8.14.0 |
| Postgres local para pruebas (opcional) | `postgresql_embedded` | 0.22.0 |
| Actualización del binario | `self_update` | 1.4.0 |
| Búsqueda (solo si hace falta) | `tantivy` | 0.27.0 |

⚠️ **Crates con poca actividad:** `rrule` (último release 04-2025), `web-push` (02-2025) y `oauth2` (01-2025). Funcionan, pero hay que vigilarlos: escribir tests de paridad de RRULE contra `rrule.js` y tener prevista la opción de mantener un fork.

### 2.3 Frontend (React + Vite con Bun)
| Uso | Paquete | Versión |
|---|---|---|
| Gestor de paquetes y scripts | **Bun** | 1.5.0 |
| UI | `react` · `react-dom` | 19.3.1 |
| Build | `vite` · `@vitejs/plugin-react` | 8.4.6 · 6.4.0 |
| Lenguaje | `typescript` | 7.1.2 (compilador nativo; verificar que el lint y los plugins lo soporten, si no quedarse en 5.x) |
| Estilos | `tailwindcss` · `@tailwindcss/vite` | 4.3.5 |
| Componentes | `radix-ui` · `shadcn` (CLI) · `lucide-react` · `sonner` · `cmdk` · `motion` | 1.10.1 · 4.24.1 · 1.96.0 · 2.0.8 · 1.1.1 · 15.0.3 |
| Rutas | `@tanstack/react-router` | 1.172.1 |
| Datos | `@tanstack/react-query` | 5.109.0 |
| Cliente API tipado | `openapi-typescript` · `openapi-fetch` | 7.13.0 · 0.17.0 |
| Validación de formularios | `zod` | 4.6.7 |
| Editor Markdown | `@milkdown/crepe` | 7.28.0 |
| Editor de flows | `@xyflow/react` | 13.1.0 (hoy se usa la 12: **revisar los cambios de la versión mayor**) |
| Arrastrar y ordenar | `@dnd-kit/core` | 6.3.1 |
| Fechas / RRULE en el front | `date-fns` · `rrule` | 4.4.0 · 2.8.1 |
| Tests | `vitest` · `@playwright/test` | 5.1.2 · 1.66.1 |

### 2.4 Infraestructura
- **PostgreSQL:** mínimo 15, recomendado 18 (confirmar la última mayor publicada antes del release).
- **Docker:** imagen `distroless` o `scratch` con el binario `musl`.
- **CI:** GitHub Actions con `cargo-deny`, `cargo-audit`, `clippy -D warnings` y build multiplataforma (`cross` o `cargo-zigbuild`).

---

## 3. Actualización final del README
El borrador para la v1 está en [`README-v1-borrador.md`](./README-v1-borrador.md). Se reemplazará el `README.md` raíz **al publicar la 1.0.0**, no antes: hasta entonces el README actual sigue describiendo la versión en npm.

Lo que cambia respecto al actual:
- Abre con **por qué existe Kimeku** (ya redactado a partir de la sección 0).
- Instalación por binario, Docker y npm (envoltorio).
- Inicio rápido con los helpers del CLI (`kimeku setup`, `kimeku db create`, `kimeku secrets`).
- Tabla de variables de configuración y referencia completa del CLI.
- Sección "Migrar desde 0.x".
- Seguridad: modelo de permisos, rotación de secretos y cómo reportar vulnerabilidades (`SECURITY.md`).
- Se quitan las referencias a Next.js, Prisma y pnpm.

---

## 4. Helpers del CLI

Sí, es posible y es una de las grandes ventajas del binario único: el mismo ejecutable que sirve la app trae las herramientas de administración. Propuesta de comandos:

### 4.1 Puesta en marcha
| Comando | Qué hace |
|---|---|
| `kimeku setup` | Asistente interactivo: pregunta URL pública y datos de Postgres, crea la BD si hace falta, genera todos los secretos, aplica migraciones y crea el primer administrador. Con `--yes` y variables de entorno funciona sin preguntas (para Docker/CI) |
| `kimeku init` | Igual que hoy: solo escribe `kimeku.toml` + `secrets.env` con secretos generados |
| `kimeku doctor` | Diagnóstico ampliado: conexión y versión de Postgres, migraciones pendientes, fuerza y permisos (`0600`) de los secretos, VAPID, URLs de callback OAuth, espacio en disco del directorio de archivos, reloj del sistema. Sale con código ≠ 0 si algo falla (útil en CI) |
| `kimeku start` | Arranca el servidor. **Ya no aplica cambios destructivos al schema**: si hay migraciones pendientes, avisa y se detiene (o las aplica con `--migrate`) |

### 4.2 Base de datos
| Comando | Qué hace |
|---|---|
| `kimeku db create` | Con una URL de superusuario (`--admin-url` o pregunta), crea el rol `kimeku` con una contraseña aleatoria y la BD, y guarda las credenciales en `secrets.env`. El superusuario no se guarda |
| `kimeku db migrate` / `db status` | Aplica o lista migraciones (embebidas en el binario) |
| `kimeku db backup` / `db restore <archivo>` | Respaldo y restauración (usa `pg_dump`/`pg_restore` si están instalados; avisa si no) |
| `kimeku db local` | Para probar sin instalar nada: descarga y arranca un Postgres embebido en `./.kimeku/pg`. Solo desarrollo y demos, nunca producción |
| `kimeku migrate-from-v0` | Respaldo automático + conversión del schema Prisma de la 0.x al de la v1 + recifrado de tokens |

### 4.3 Secretos (`kimeku secrets`)
| Comando | Qué hace |
|---|---|
| `kimeku secrets generate [--length 128] [--format hex\|base64url]` | Imprime un secreto aleatorio. **128 caracteres hex = 64 bytes = 512 bits** de entropía, generados con el CSPRNG del sistema |
| `kimeku secrets list` | Lista los secretos configurados, ocultando su valor (`AUTH_SECRET  ••••••a91f  creado 2026-12-28`) |
| `kimeku secrets rotate <nombre>\|--all [--restart]` | Genera un valor nuevo, guarda una copia de seguridad del archivo anterior (`secrets.env.bak-<fecha>`) y aplica la rotación según el tipo de secreto (ver abajo). Con `--restart`, reinicia o recarga el servicio |

**Cómo debe rotar cada secreto** (no todos se pueden cambiar sin más):
| Secreto | Efecto de cambiarlo | Rotación propuesta |
|---|---|---|
| Clave de sesiones (`AUTH_SECRET`) | Cierra la sesión de todo el mundo | **Llavero**: la clave nueva firma y la anterior solo verifica durante un periodo de gracia (p. ej. 7 días). Con `--force` se invalida todo al instante (útil si se filtró) |
| Clave de cifrado (`INTEGRATIONS_ENCRYPTION_KEY`) | Los tokens OAuth y secretos de webhooks quedarían ilegibles | Cada valor cifrado lleva el id de la clave (`enc:v2:<kid>:…`). Rotar agrega una clave nueva y `kimeku secrets reencrypt` recifra todo en segundo plano; la anterior se borra al terminar |
| Secretos de webhooks Git | Los webhooks dejan de validar | `kimeku webhooks rotate [--binding <id>]`: genera el secreto nuevo y lo actualiza en GitHub/GitLab vía API |
| VAPID (push) | Las suscripciones push existentes dejan de funcionar | `kimeku vapid generate` (reemplaza `npx web-push generate-vapid-keys`). Avisar de que los usuarios tendrán que volver a aceptar las notificaciones |
| `CRON_SECRET` | — | **Desaparece**: el planificador corre dentro del proceso y no necesita llamar a un endpoint HTTP |

**`--restart`:** si Kimeku está instalado como servicio (`kimeku service install`), reinicia con `systemctl` / `launchctl` / el servicio de Windows. Mejor aún, el servidor puede **recargar los secretos con `SIGHUP`** sin cortar conexiones; `--restart` haría eso por defecto y el reinicio completo quedaría como respaldo.

### 4.4 ¿Un secreto para usar la API?
**No recomiendo usar un secreto global (como `AUTH_SECRET`) para la API.** Si se filtra, da acceso total, no se sabe quién lo usó y rotarlo rompe todas las integraciones a la vez. Lo correcto son **API keys por usuario o por integración**, que el CLI también puede crear:

| Comando | Qué hace |
|---|---|
| `kimeku apikey create --user <email> --name "CI deploy" --scopes read:processes,write:bitacora [--expires 90d]` | Crea la clave y la **muestra una sola vez**: `kmk_live_<prefijo>_<secreto>` (secreto de 64 bytes). En la BD solo se guarda su SHA-256 |
| `kimeku apikey list [--user]` / `apikey revoke <prefijo>` | Listar (sin mostrar secretos) y revocar |
| `kimeku apikey create --service <nombre>` | Clave de una **cuenta de servicio** (usuario técnico sin login), para integraciones que no deben depender de una persona |

### 4.5 Usuarios, operación y mantenimiento
| Comando | Qué hace |
|---|---|
| `kimeku user create --admin` / `user reset-password <email>` / `user set-role <email> <rol>` | Primer admin sin registro abierto; recuperar acceso si se pierde la contraseña |
| `kimeku service install\|uninstall\|status` | Instala Kimeku como servicio del sistema (systemd, launchd, Windows) |
| `kimeku upgrade` | Descarga la última versión desde GitHub Releases, verifica la firma, hace respaldo de la BD y aplica migraciones |
| `kimeku config show` | Configuración efectiva, con los secretos ocultos |
| `kimeku files gc` / `search reindex` | Borrar archivos huérfanos; reconstruir el índice de búsqueda |
| `kimeku completions <bash\|zsh\|fish\|powershell>` | Autocompletado del shell |

Todos los comandos que tocan secretos escriben con permisos `0600`, nunca imprimen un secreto salvo los de `generate` y `apikey create`, y aceptan `--json` para usarse desde scripts.

---

## 5. Fases

Cada fase termina con un criterio de salida verificable. No incluyo fechas: dependen del equipo disponible.

**Fase 0 — Decisiones y red de seguridad (sobre la v0)**
- Cerrar las decisiones de la sección 1 (por lo menos D3–D5, T1–T4, T11–T12, O1, O3).
- Parche **v0.1.4** con los dos riesgos explotables hoy: SVG servido en línea y adjuntos con ruta libre (además de `requireRole` en `addStepComment`/`attachToStep`).
- Tests de contrato de `/api/v1` contra la v0, usando la spec OpenAPI.
- ✅ Salida: decisiones escritas en este documento; v0.1.4 publicada; suite de contrato pasando en la v0.

**Fase 1 — Esqueleto**
- Workspace Cargo (`kimeku-server`, `kimeku-cli`, `kimeku-core`, `kimeku-authz`), CI, migración SQL inicial desde el schema Prisma, configuración, logs, `/healthz`.
- CLI: `init`, `setup`, `doctor`, `db *`, `secrets *`, `start`.
- Front: proyecto Vite + Bun con el design system de shadcn migrado y el cliente generado desde OpenAPI.
- ✅ Salida: `kimeku setup && kimeku start` levanta una app vacía con login, en las 5 plataformas.

**Fase 2 — Identidad y permisos**
- Usuarios, sesiones, OAuth GitHub/GitLab, invitaciones, API keys, módulo `authz` con su matriz de tests, tabla `files`.
- ✅ Salida: matriz de permisos 100 % cubierta por tests; login con usuarios de la v0 (hashes bcrypt) funcionando.

**Fase 3 — Paridad funcional**
- Procesos y versiones, bitácora, historial, todos con RRULE y alarmas, áreas, organigrama, clientes y portal (SSE + `LISTEN/NOTIFY`), búsqueda, integración Git.
- Trazabilidad: `activity_log`, `flow_versions`, registro de cambios de jerarquía y orden, diff y restauración de versiones.
- ✅ Salida: la suite de contrato de la fase 0 pasa contra la v1; `kimeku migrate-from-v0` probado con una copia real de datos; cualquier cambio a un proceso o flow (contenido, jerarquía u orden) aparece en su línea de tiempo con autor y fecha.

**Fase 4 — Motor de flows y novedades**
- Ejecución de flows con la cola, nodos humanos (`WAITING_INPUT`), reintentos; funciones nuevas priorizadas en D6.
- ✅ Salida: un flow disparado por webhook se ejecuta de punta a punta con sus registros por nodo.

**Fase 5 — Publicación**
- Binarios firmados, imagen Docker, envoltorio npm, `kimeku upgrade`, README final, `SECURITY.md`, guía de migración desde 0.x.
- ✅ Salida: **v1.0.0** publicada; instalación limpia y migración desde 0.1.x probadas en Linux, macOS y Windows.

**Después de la 1.0 — Agentes guía (v1.x)**
- Agentes que acompañan en actividades y flujos usando los pasos estructurados, el `activity_log` y la API con los permisos de la persona.
