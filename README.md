# Kimeku

[![release](https://img.shields.io/github/v/release/devitzperu/kimeku)](https://github.com/devitzperu/kimeku/releases)
[![npm version](https://img.shields.io/npm/v/@devitzperu/kimeku.svg)](https://www.npmjs.com/package/@devitzperu/kimeku)
[![license](https://img.shields.io/badge/license-Sustainable%20Use-blue.svg)](./LICENSE)

> **Versión 0.2.0 en desarrollo.** La 0.2.0 es un comienzo desde cero: **no es compatible con la 0.1.x** (la última publicada en npm es la 0.1.3, en la rama [`main`](https://github.com/devitzperu/kimeku/tree/main)) y no hay ruta de migración de datos. Ver [La 0.2 y la 0.1.x](#la-02-y-la-01x).

**Las actividades de tu empresa, con su orden, su jerarquía y la historia de cada cambio.** Un producto de Devitz.

## Por qué nace Kimeku

Kimeku nace para gestionar las actividades del día a día y de los proyectos de una empresa sin perder el hilo de cómo se organiza: qué se hace, en qué orden, dentro de qué proceso y cómo ha cambiado todo eso con el tiempo.

Centraliza en un solo lugar la documentación del paso a paso de cada proceso y flujo, con su jerarquía, su orden y la trazabilidad de cada cambio. Así es más fácil compartir ideas dentro del equipo y el conocimiento deja de depender de pocas personas. Además de documentar, Kimeku **ejecuta** flujos (al estilo n8n) y registra cada ejecución, y sigue el código vinculado en GitHub y GitLab para que la documentación no se aleje de lo que realmente se ejecuta.

Kimeku es un único binario (servidor web + herramientas de administración) que solo necesita PostgreSQL.

## Qué hace

- **Procesos** paso a paso, en árbol (mover y reordenar), con versiones, diff entre versiones y restauración. Bloques de código vinculados a un repositorio GitHub o GitLab (sincronización, commit y webhook de push).
- **Trazabilidad**: cada cambio (contenido, jerarquía u orden) de procesos, flows, bitácora, historial, todos, archivos y usuarios queda en `activity_log` con autor y fecha. Cada entidad tiene su línea de tiempo y los administradores ven la auditoría de toda la organización.
- **Bitácora** de decisiones e incidencias ligadas a procesos, con versiones.
- **Historial de ejecuciones** de procesos: pasos con inicio, fin u omisión, comentarios y adjuntos.
- **Flows**: editor visual con versiones, diff y restauración. Un motor los ejecuta nodo a nodo (`start`, `end`, `set`, `condition`, `delay`, `http_request`, `human_task`, `note`) con registro por nodo. Se disparan a mano, por webhook o con programaciones cron (5 campos y zona horaria IANA, mínimo cada minuto, hasta 10 por flow); las tareas humanas esperan a que una persona las complete. La página *Flujos → Ejecuciones* lista las ejecuciones de todos los flows.
- **Todos** (actividades del día a día) con transiciones con motivo, recurrencia RRULE, alarmas Web Push y vista de equipo según el organigrama.
- **Organización**: áreas con miembros, organigrama, clientes y tags.
- **Portal de clientes** (rol `CLIENT`): cada cliente ve en tiempo real (SSE) solo lo que se comparte con él.
- **Permisos** por rol (`ADMIN`, `EDITOR`, `VIEWER`, `CLIENT`), área, cliente y dueño del recurso, verificados en el servidor en cada petición.
- **Búsqueda global** en procesos, bitácoras, actividades y clientes (texto completo en español + tolerancia a errores de tipeo con `pg_trgm`).
- **API REST** documentada con OpenAPI, con API keys por usuario o por cuenta de servicio y scopes.
- **Archivos** subidos con control de pertenencia.

## Requisitos

| | |
|---|---|
| Sistema | **Linux** (Ubuntu es la plataforma principal). Windows y macOS no están soportados por ahora |
| PostgreSQL | **Mínimo 18, recomendado 19**, codificación UTF-8, con las extensiones `citext`, `pg_trgm` y `unaccent` |
| Node.js / npm | Solo para el instalador npm; el servidor no usa Node |
| Zonas horarias | Paquete `tzdata` (base IANA del sistema; Ubuntu lo trae instalado) |
| Opcional | `pg_dump` / `pg_restore` (para `kimeku db backup` / `restore`), systemd (para `kimeku service`) |

`kimeku setup`, `kimeku doctor` y `kimeku start` validan los requisitos y **se detienen** si falta algo.

## Inicio rápido

```bash
npm install -g @devitzperu/kimeku    # instala el binario nativo para Linux (desde la 0.2.0)
mkdir -p /srv/kimeku && cd /srv/kimeku
```

**Con un superusuario de PostgreSQL** (Kimeku crea el rol y la base con una contraseña aleatoria; la URL del superusuario no se guarda):

```bash
kimeku setup --admin-url postgresql://postgres@localhost/postgres
```

**Sin superusuario**: crea a mano un rol (por defecto `kimeku`) y una base de la que sea dueño (por defecto `kimeku`), pon su contraseña en `secrets.env` y ejecuta el asistente:

```bash
echo 'KIMEKU_DB_PASSWORD=...' >> secrets.env && chmod 600 secrets.env
kimeku setup
```

El asistente valida el sistema, la configuración, PostgreSQL (versión, UTF-8, permisos, extensiones), genera los secretos, aplica las migraciones y crea la organización y el primer administrador. Se puede volver a ejecutar sin romper nada. Para automatizarlo:

```bash
kimeku setup --yes --admin-url postgresql://postgres@localhost/postgres \
  --public-url https://kimeku.miempresa.com --admin-email admin@miempresa.com
```

Arranque:

```bash
kimeku start                                   # http://127.0.0.1:3000
sudo kimeku service install --user kimeku      # o como servicio systemd
```

Para el servicio, crea antes un usuario de sistema sin privilegios (`sudo useradd --system --shell /usr/sbin/nologin kimeku`) con acceso al directorio de Kimeku; el comando se niega a correr Kimeku como root.

`kimeku start` se detiene si hay migraciones pendientes: haz un respaldo (`kimeku db backup`) y aplícalas con `kimeku db migrate` o `kimeku start --migrate`.

## Configuración

Prioridad, de menor a mayor: valores por defecto → `kimeku.toml` (ajustes no secretos) → `secrets.env` (secretos, permisos `0600`) → variables de entorno. Cada clave tiene su variable: `public_url` ↔ `KIMEKU_PUBLIC_URL`. El directorio de trabajo se elige con `--dir`/`-C` o `KIMEKU_HOME` (por defecto el actual). `kimeku config` muestra la configuración efectiva con los secretos ocultos.

| Clave (`kimeku.toml`) | Por defecto | Descripción |
|---|---|---|
| `public_url` | `http://localhost:3000` | URL pública (enlaces, OAuth, cookies). Con `https://` la cookie de sesión es `__Host-kimeku_session` (`Secure`) y se envía `Strict-Transport-Security` |
| `host` / `port` | `127.0.0.1` / `3000` | Dirección de escucha |
| `database_url` | — | URL completa de PostgreSQL; si falta se arma con `db_*` |
| `db_host`, `db_port`, `db_user`, `db_name` | `localhost`, `5432`, `kimeku`, `kimeku` | Conexión a PostgreSQL |
| `db_params` | — | Parámetros extra, p. ej. `sslmode=require` |
| `db_max_connections` | `20` | Tamaño del pool |
| `data_dir` | `./data` | Archivos subidos |
| `max_upload_mb` | `25` | Tamaño máximo de subida (1 a 1024) |
| `open_signup` | `false` | Registro abierto; por defecto solo por invitación |
| `session_ttl_hours` | `336` (14 días) | Vida de una sesión |
| `trusted_proxies` | `[]` | Proxies inversos de confianza (CIDR). Solo desde ellos se lee la IP del cliente en `X-Forwarded-For`/`Forwarded`. En variable de entorno, separados por comas |
| `enable_docs` | `true` | Sirve `/docs` y `/api/openapi.json` |
| `disable_scheduler` | `false` | Desactiva las tareas programadas (alarmas, limpieza, cola y planificador cron de flows) |
| `log_format` | `pretty` | `pretty` o `json` |
| `gitlab_base_url`, `github_base_url`, `github_api_url` | — | GitLab autoalojado o GitHub Enterprise |
| `vapid_subject` | — | Contacto para Web Push (`mailto:` o `https://`) |

Secretos (`secrets.env` o entorno; los genera `kimeku setup`):

| Variable | Descripción |
|---|---|
| `KIMEKU_DB_PASSWORD` | Contraseña del rol de PostgreSQL |
| `KIMEKU_SESSION_KEYS` | Llavero de sesiones `kid:secreto,...` (el primero firma, todos verifican) |
| `KIMEKU_ENCRYPTION_KEYS` | Llavero AES-256-GCM `kid:base64,...` (el primero cifra, todos descifran) |
| `KIMEKU_VAPID_PUBLIC_KEY`, `KIMEKU_VAPID_PRIVATE_KEY` | Notificaciones push (`kimeku vapid generate`) |
| `KIMEKU_GITHUB_CLIENT_ID`, `KIMEKU_GITHUB_CLIENT_SECRET` | App OAuth de GitHub (vincular repositorios) |
| `KIMEKU_GITLAB_CLIENT_ID`, `KIMEKU_GITLAB_CLIENT_SECRET` | App OAuth de GitLab |

**Detrás de un proxy inverso** (nginx, Caddy…): escucha en `127.0.0.1`, pon `public_url` con `https://` y declara el proxy en `trusted_proxies` (p. ej. `["127.0.0.1/32"]`). Sin eso, todas las peticiones comparten la IP del proxy y los límites de intentos por IP se aplican a todos a la vez.

## CLI

Todos los comandos aceptan `-h`/`--help` (o `kimeku help <comando>`), y las opciones globales `--dir`/`-C` y `--json`.

| Comando | Qué hace |
|---|---|
| `kimeku setup [--yes] [--admin-url URL] [--reset-db-password] [--public-url] [--host] [--port] [--db-host] [--db-port] [--db-user] [--db-name] [--data-dir] [--admin-email] [--admin-name] [--org-name] [--add-admin]` | Asistente de instalación |
| `kimeku init [--force] [...]` | Solo crea `kimeku.toml` y `secrets.env` con secretos generados |
| `kimeku doctor` | Diagnóstico completo; sale con código ≠ 0 si hay errores |
| `kimeku start [--migrate]` | Arranca el servidor |
| `kimeku config` | Configuración efectiva (secretos ocultos) |
| `kimeku db create [--admin-url URL] [--reset-password]` | Crea el rol y la base con contraseña aleatoria |
| `kimeku db check` | Valida los requisitos de PostgreSQL |
| `kimeku db migrate` / `kimeku db status` | Aplica / lista migraciones |
| `kimeku db backup [-o archivo]` / `kimeku db restore <archivo> [-y]` | Respaldo y restauración con `pg_dump`/`pg_restore` |
| `kimeku secrets generate [-l 128] [-f hex\|base64url]` | Imprime un secreto aleatorio (128 caracteres hex = 512 bits) |
| `kimeku secrets list` | Secretos configurados, valores ocultos |
| `kimeku secrets rotate <session\|encryption\|database>\|--all [--force] [--restart]` | Rota con copia `secrets.env.bak-<fecha>` |
| `kimeku secrets reencrypt [--restart]` | Recifra los datos con la clave activa y retira las anteriores |
| `kimeku apikey create --user <email>\|--service <nombre> --name <n> --scopes a,b [--expires 90d]` | Crea una API key y la muestra una sola vez |
| `kimeku apikey list [--user <email>]` / `kimeku apikey revoke <prefijo>` | Lista / revoca |
| `kimeku user create --email --name [--role VIEWER] [--password-stdin]` | Crea un usuario |
| `kimeku user reset-password <email> [--password-stdin]` | Nueva contraseña y cierre de sus sesiones |
| `kimeku user set-role <email> <ADMIN\|EDITOR\|VIEWER>` / `kimeku user list` | Cambia rol / lista |
| `kimeku vapid generate [--force] [--subject]` | Claves VAPID para notificaciones push |
| `kimeku service install [--user kimeku]` / `uninstall` / `status` / `restart` | Servicio systemd `kimeku` |
| `kimeku completions <bash\|zsh\|fish\|elvish\|powershell>` | Autocompletado del shell |

Scopes de API keys: `read:processes`, `write:processes`, `read:bitacora`, `write:bitacora`, `read:historial`, `write:historial`, `read:todos`, `write:todos`, `read:flows`, `write:flows`, `execute:flows`, `read:files`, `write:files`, `admin`.

Rotación completa de la clave de cifrado:

```bash
kimeku secrets rotate encryption --restart
kimeku secrets reencrypt --restart
```

## API

- Rutas bajo `/api` (p. ej. `/api/processes`, `/api/flows/{id}/versions`), JSON en `camelCase`.
- Especificación: `/api/openapi.json`. Referencia interactiva: `/docs` (servida desde el binario, sin CDN). Ambas se desactivan con `enable_docs = false`.
- Autenticación por API key: cabecera `X-API-Key: kmk_<prefijo>_<secreto>` (o `Authorization: Bearer kmk_...`).
- Webhook de flows: `POST /api/webhooks/flows/{id}` con el token en la cabecera `X-Kimeku-Webhook-Token`.
- Disparadores cron de flows: `{"type": "cron", "config": {"expression": "0 9 * * 1-5", "timezone": "America/Lima"}}` en `triggers`; `POST /api/flows/cron-preview` devuelve las 3 próximas ejecuciones. Las zonas horarias se leen de la base IANA del sistema (paquete `tzdata`).
- Trazabilidad: `GET /api/activity/feed` (actividad que cada persona puede ver), `GET /api/flow-executions` (todas las ejecuciones visibles), comparación y restauración de versiones de bitácora (`/api/bitacora/{id}/versions/{a}/diff/{b}`, `POST .../versions/{v}/restore`) y `POST /api/todos/{id}/start-historial` para ejecutar el proceso de una actividad.
- Las respuestas de detalle incluyen permisos calculados en el servidor (`canEdit`, `canExecute`, `canRestore`…).
- Salud: `/api/healthz` y `/api/readyz`.

## Seguridad

Resumen (detalle en [docs/seguridad.md](./docs/seguridad.md)):

- Sesiones en base de datos con cookie `HttpOnly`/`SameSite=Lax` (`__Host-` con https) y token CSRF (`X-CSRF-Token`) en toda petición que modifica datos.
- Contraseñas con Argon2id (único formato aceptado). API keys `kmk_...` guardadas solo como hash SHA-256.
- Tokens OAuth, secretos de webhooks y cabeceras de nodos `http_request` cifrados con AES-256-GCM y un llavero rotable sin perder datos.
- Archivos: tipo detectado por contenido, rutas generadas por el servidor, descarga autorizada por el recurso padre, SVG siempre como adjunto.
- Nodos `http_request` con protección SSRF (sin redes privadas, loopback ni metadatos de la nube; sin redirecciones).
- Límites de intentos en login, registro, invitaciones, cambio de contraseña y webhooks.
- Cabeceras de seguridad (CSP estricta, `nosniff`, `X-Frame-Options: DENY`).

Para reportar una vulnerabilidad usa los avisos de seguridad (*Security advisories*) del repositorio en GitHub, no un issue público.

## La 0.2 y la 0.1.x

La 0.2.0 es un producto nuevo que empieza desde cero (backend en Rust, esquema SQL nuevo, frontend React nuevo) y **no es compatible con la 0.1.x**:

- No hay ruta de migración: los datos de una instalación 0.1.x no se importan. Instala la 0.2 en una base de datos nueva con `kimeku setup`.
- Solo se aceptan los formatos de la 0.2: contraseñas Argon2id, API keys `kmk_...` y secretos cifrados `enc:v2:...`. Los hashes bcrypt, las API keys `dia_...` y el cifrado `enc:v1:` de la 0.1.x se rechazan.
- La API vive bajo `/api/...` (por ejemplo `/api/processes`); **no existe `/api/v1`**. La especificación OpenAPI está en `/api/openapi.json`.

## Hoja de ruta

- **0.2** (en desarrollo): backend en Rust, CLI de administración, trazabilidad completa, motor de flows, frontend React nuevo y distribución por npm.
- **1.0**: estabilización; imagen de contenedor.
- **1.x**: agentes guía que acompañan a cada persona en las actividades y flujos que realiza.

## Pendiente

- Funciones Enterprise (`.ee`): candidatas, los agentes guía/IA y la trazabilidad de ejecución de procesos. Lista final por definir.
- Imagen de contenedor (Docker u otra herramienta): por decidir.
- Publicar el paquete npm de la 0.2.0 (el empaquetado y los flujos de release ya están en `npm/` y `.github/workflows/`).

## Desarrollo

Rust 1.101 (Axum 0.8, sqlx 0.9, Tokio) y React 19.3 + Vite 8 + TypeScript 7 + Tailwind 4 + `@xyflow/react` 13, gestionado con Bun. Convenciones y comandos en [docs/desarrollo-v0.2.md](./docs/desarrollo-v0.2.md).

## Enlaces

- **Releases**: https://github.com/devitzperu/kimeku/releases
- **Issues**: https://github.com/devitzperu/kimeku/issues
- **npm**: https://www.npmjs.com/package/@devitzperu/kimeku

## Licencia

Distribuido bajo la **Kimeku Sustainable Use License** ([LICENSE](./LICENSE)): uso y modificación para fines internos de tu empresa, personales o no comerciales; redistribución solo gratuita y sin fines comerciales. Los archivos con `.ee.` en el nombre o `.ee` en la carpeta requieren una licencia Enterprise ([LICENSE_EE.md](./LICENSE_EE.md)). Para uso comercial o enterprise, contacta a Devitz.
