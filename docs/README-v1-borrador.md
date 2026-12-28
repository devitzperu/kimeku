<!--
BORRADOR del README para Kimeku 1.0 (versión en Rust).
Reemplaza al README.md raíz al publicar la 1.0.0, no antes.
Las marcas [POR DEFINIR] dependen de las decisiones de docs/plan-migracion-rust.md (sección 1).
-->

# Kimeku

[![release](https://img.shields.io/github/v/release/devitzperu/kimeku)](https://github.com/devitzperu/kimeku/releases)
[![npm version](https://img.shields.io/npm/v/@devitzperu/kimeku.svg)](https://www.npmjs.com/package/@devitzperu/kimeku)
[![license](https://img.shields.io/badge/license-Sustainable%20Use-blue.svg)](./LICENSE)

**Las actividades de tu empresa, con su orden, su jerarquía y la historia de cada cambio.**

Kimeku nace para gestionar las actividades del día a día y de los proyectos de una empresa sin perder el hilo de cómo se organiza: qué se hace, en qué orden, dentro de qué proceso y cómo ha cambiado todo eso con el tiempo.

Centraliza en un solo lugar la documentación del paso a paso de cada proceso y flujo, y guarda la trazabilidad de cada cambio. Así es más fácil compartir ideas dentro del equipo, y el conocimiento deja de depender de pocas personas. Además, sigue el código vinculado en tus repositorios para que la documentación no se aleje de lo que realmente se ejecuta.

> **Próximamente:** agentes guía que te acompañan en las actividades y flujos que realizas.

Kimeku es un único ejecutable: sin Node, sin dependencias, solo necesita PostgreSQL.

## Qué hace

- **Procesos** documentados paso a paso, organizados en jerarquía y con orden propio, y bloques de código sincronizados con repositorios GitHub y GitLab.
- **Trazabilidad completa**: cada cambio en un proceso o flujo (contenido, jerarquía u orden) queda en su línea de tiempo con autor, fecha y motivo; compara versiones y restaura la que necesites.
- **Bitácora** de decisiones e incidencias ligadas a procesos.
- **Historial de ejecuciones**: cada vez que se ejecuta un proceso queda registrado paso a paso, con comentarios y adjuntos.
- **Flows**: diseña flujos visuales, con historial de versiones, y dispáralos por webhook; Kimeku los ejecuta nodo a nodo, con pasos que esperan a una persona.
- **Todos** con recurrencia, alarmas push y vista de equipo según el organigrama.
- **Portal de clientes**: cada cliente ve en tiempo real solo lo que compartes con él.
- **Permisos por área, cliente y dueño**, con roles ADMIN, EDITOR, VIEWER y CLIENT.
- **API REST** con API keys por usuario y por integración, y especificación OpenAPI.
- **Búsqueda global** en procesos, bitácora, todos y clientes.

## Instalación

Requiere **PostgreSQL 15 o superior**.

**Binario** (Linux, macOS, Windows):
```bash
curl -fsSL https://github.com/devitzperu/kimeku/releases/latest/download/install.sh | sh
```
[POR DEFINIR — O1: confirmar script de instalación, Homebrew y Scoop.]
O descarga el binario de tu plataforma en [Releases](https://github.com/devitzperu/kimeku/releases).

**Docker:**
```bash
docker run -d -p 3000:3000 -v kimeku-data:/data --env-file secrets.env ghcr.io/devitzperu/kimeku:1
```

**npm** (descarga el binario de tu plataforma):
```bash
npm install -g @devitzperu/kimeku
```

## Inicio rápido

```bash
kimeku setup     # asistente: base de datos, secretos, primer administrador
kimeku start     # http://localhost:3000
```

¿Solo quieres probarlo, sin instalar Postgres?
```bash
kimeku db local && kimeku setup --yes && kimeku start
```
(`db local` usa un Postgres embebido para pruebas; no lo uses en producción.)

Para dejarlo corriendo como servicio del sistema:
```bash
kimeku service install
```

## Configuración

La configuración vive en dos archivos que crea `kimeku setup`:
- `kimeku.toml`: ajustes no secretos.
- `secrets.env`: secretos, con permisos `0600`.

Las variables de entorno siempre tienen prioridad (útil en Docker).

| Variable | Obligatoria | Descripción |
|---|---|---|
| `KIMEKU_PUBLIC_URL` | Sí | URL pública, p. ej. `https://kimeku.miempresa.com` |
| `KIMEKU_DATABASE_URL` (o `DB_*`) | Sí | Conexión a PostgreSQL |
| `KIMEKU_SESSION_KEYS` | Sí | Claves de sesión (las genera `kimeku secrets`) |
| `KIMEKU_ENCRYPTION_KEYS` | Sí | Claves para cifrar tokens OAuth y secretos de webhooks |
| `KIMEKU_PORT` | No | Puerto, por defecto `3000` |
| `KIMEKU_DATA_DIR` | No | Archivos subidos, por defecto `./data` |
| `KIMEKU_MAX_UPLOAD_MB` | No | Tamaño máximo de subida, por defecto `25` |
| `KIMEKU_OPEN_SIGNUP` | No | `true` permite el registro abierto; por defecto solo por invitación |
| `KIMEKU_VAPID_*` | No | Notificaciones push (`kimeku vapid generate`) |
| `KIMEKU_GITHUB_*` / `KIMEKU_GITLAB_*` | No | Login e integración con GitHub / GitLab |

[POR DEFINIR — T10: nombres definitivos de variables.]

## CLI

```
kimeku setup                     Asistente de instalación
kimeku start [--migrate]         Arranca el servidor
kimeku doctor                    Diagnóstico completo

kimeku db create|migrate|status|backup|restore|local
kimeku secrets generate|list|rotate [--restart]
kimeku apikey create|list|revoke
kimeku user create|reset-password|set-role
kimeku vapid generate
kimeku webhooks rotate
kimeku service install|uninstall|status
kimeku upgrade
kimeku migrate-from-v0
```
Ejecuta `kimeku <comando> --help` para ver todas las opciones.

## API

- Referencia interactiva: `/docs`
- Especificación: `/api/openapi.json`
- Autenticación: cabecera `X-API-Key: kmk_live_…`. Crea claves desde la interfaz o con `kimeku apikey create`.

## Seguridad

- Permisos verificados en el servidor en cada petición, por rol, área, cliente y dueño del recurso.
- Contraseñas con Argon2id; tokens de integraciones cifrados con AES-256-GCM.
- Rotación de secretos sin cerrar sesiones: `kimeku secrets rotate`.
- Para reportar una vulnerabilidad, consulta [SECURITY.md](./SECURITY.md).

## Migrar desde 0.x

```bash
kimeku db backup                 # o tu respaldo habitual
kimeku migrate-from-v0           # convierte la base de datos y recifra los tokens
kimeku start
```
Los usuarios conservan su contraseña y las API keys existentes siguen funcionando. Detalles en [docs/migrar-desde-0x.md](./docs/migrar-desde-0x.md).

## Actualizar

```bash
kimeku upgrade
```

## Desarrollo

Backend en Rust (Axum, SQLx, Tokio) y frontend en React con Vite, gestionado con Bun.

```bash
bun install --cwd web
cargo run -p kimeku-cli -- db local
cargo run -p kimeku-cli -- start
bun run --cwd web dev
```

## Enlaces

- **Releases**: https://github.com/devitzperu/kimeku/releases
- **Issues**: https://github.com/devitzperu/kimeku/issues
- **npm**: https://www.npmjs.com/package/@devitzperu/kimeku

## Licencia

Distribuido bajo la **Kimeku Sustainable Use License**: self-host gratuito para uso interno y no comercial.
Las funciones Enterprise (archivos `.ee`) requieren licencia comercial ([LICENSE_EE.md](./LICENSE_EE.md)). [POR DEFINIR — D3: lista de funciones Enterprise.]
Para uso comercial o enterprise, contacta a Devitz.
