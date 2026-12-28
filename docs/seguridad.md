# Seguridad de Kimeku 0.2

Modelo de seguridad, resultado de la revisión del 28-12-2026, cómo reportar vulnerabilidades y recomendaciones para quien opera una instalación.

## Reportar una vulnerabilidad

Usa los avisos de seguridad privados del repositorio en GitHub (pestaña *Security* → *Report a vulnerability*). No abras un issue público ni publiques detalles hasta que haya una versión corregida. Indica la versión afectada, los pasos para reproducirlo y el impacto que observas.

## Modelo de seguridad

### Autenticación
- **Sesiones de navegador** guardadas en la base de datos (se pueden revocar). Cookie `kimeku_session` con `HttpOnly` y `SameSite=Lax`; con `public_url` https se llama `__Host-kimeku_session` (`Secure`, `Path=/`, sin `Domain`) y el servidor envía `Strict-Transport-Security` (1 año, subdominios incluidos). Vida configurable con `session_ttl_hours`.
- **CSRF**: toda petición con cookie que modifica datos (POST/PUT/PATCH/DELETE) exige la cabecera `X-CSRF-Token`, que devuelve `GET /api/auth/me`.
- **API keys** (`X-API-Key: kmk_<prefijo>_<secreto>` o `Authorization: Bearer kmk_...`): secreto de 512 bits, se muestran una sola vez y en la base solo se guarda su SHA-256. Tienen scopes y caducidad opcional. Una API key no puede crear otras API keys. Solo se acepta el formato exacto `kmk_<8 hex>_<128 hex>`: cualquier otro (p. ej. las claves `dia_` de la v0.1) se rechaza sin consultar la base.
- **Contraseñas** con Argon2id, único formato aceptado (los hashes bcrypt de la v0.1 se rechazan: la 0.2 no es compatible con la 0.1.x). Todo cálculo de hash pasa por un semáforo global (número de CPUs, mínimo 2): si se satura, el servidor responde 503 con `Retry-After` en vez de encolar trabajo sin límite.
- **Registro** solo por invitación salvo `open_signup = true`. Una invitación solo vale mientras quien la emitió siga siendo ADMIN activo.

### Autorización
- Cada handler comprueba permisos con `kimeku_authz::can` según rol (`ADMIN`, `EDITOR`, `VIEWER`, `CLIENT`), área, cliente y dueño del recurso. El frontend no decide nada.
- Todas las consultas filtran por organización; para `CLIENT`, además por su cliente en el propio SQL. La búsqueda global aplica la autorización dentro del SQL.
- Un recurso de otra organización o no visible responde 404, para no revelar que existe.

### Cifrado y secretos
- Tokens OAuth, secretos de webhooks y valores de cabeceras de los nodos `http_request` se cifran con AES-256-GCM. Cada valor lleva el id de la clave (`enc:v2:<kid>:…`), lo que permite rotar sin perder datos (`kimeku secrets rotate encryption` + `kimeku secrets reencrypt`). Es el único formato cifrado aceptado (el `enc:v1:` de la v0.1 da error al descifrar).
- Las sesiones se firman con un llavero: rotar agrega una clave nueva sin cerrar sesiones; `--force` las invalida todas.
- `secrets.env` se escribe con permisos `0600`; el CLI nunca imprime secretos salvo los de `secrets generate` y `apikey create`. `doctor` revisa su fuerza y permisos.
- Los logs registran la plantilla de la ruta (`/api/auth/invitations/{token}`), nunca la URI real.

### Archivos
- El tipo se detecta por contenido (se ignora el `Content-Type` del navegador) y la ruta en disco la genera el servidor.
- La descarga se autoriza según el recurso padre (proceso, bitácora o paso de historial); un archivo pendiente solo lo ve quien lo subió.
- Todo se descarga como adjunto salvo imágenes rasterizadas y PDF; los SVG siempre como adjunto, con `nosniff` y `CSP: sandbox`. Hay cuota de archivos pendientes por usuario.

### Flows y peticiones salientes
- Los nodos `http_request` solo usan `http`/`https`, resuelven el DNS y rechazan cualquier dirección privada o reservada (loopback, RFC 1918, link-local y metadatos de la nube, CGNAT, IPv4 embebidas en IPv6…). Se conectan a la IP ya validada, sin redirecciones ni proxy, con timeout y tamaño de respuesta acotados. El host de la URL no admite plantillas.
- Webhook de flows: token solo en la cabecera `X-Kimeku-Webhook-Token` (se rechaza en la URL), comparado en tiempo constante; flow inexistente, inactivo o token incorrecto dan la misma respuesta 404.
- Webhooks de GitHub/GitLab verificados con su firma/secreto y deduplicados por id de entrega.

### Límites
- Intentos: login por IP + email y por cuenta, registro, invitaciones y cambio de contraseña, con bloqueos crecientes. IPv6 se agrupa por /64.
- Webhooks y ejecución manual de flows con límites por IP, por flow y por usuario; el motor limita las ejecuciones simultáneas por organización.
- Portal SSE: revalida la sesión en cada evento, duración máxima y número de conexiones por usuario.
- Los limitadores viven en memoria de cada instancia.

### Cabeceras HTTP
CSP estricta (`script-src 'self'`, `frame-ancestors 'none'`, `object-src 'none'`), `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`, `Referrer-Policy: strict-origin-when-cross-origin` y `Permissions-Policy`. La referencia `/docs` se sirve desde el binario, sin CDN ni scripts en línea.

## Revisión de seguridad del 28-12-2026

Revisión del código de la v0.2 antes de publicarla. Todo lo encontrado se corrigió en la misma rama, con tests. Resumen por área:

| Área | Hallazgo | Corrección |
|---|---|---|
| Contraseñas | Calcular hashes sin límite permitía agotar CPU y memoria con peticiones de login | Semáforo global para Argon2 con respuesta 503 |
| Intentos | Límites solo por IP; detrás de un proxy todos compartían la IP; `X-Forwarded-For` no era confiable | Límite adicional por cuenta, reserva atómica de intentos, IPv6 por /64 y `trusted_proxies` |
| Invitaciones | Podían seguir valiendo tras degradar a quien invitó | Solo valen con un ADMIN activo; se borran al degradarlo, desactivarlo o eliminarlo |
| API keys | Una API key podía crear otras | Prohibido (403) |
| Cookies | Cookie de sesión sin prefijo `__Host-` con https | `__Host-kimeku_session` + HSTS |
| `/docs` | Scripts cargados desde un CDN | Servidos desde el binario con CSP `script-src 'self'`; `enable_docs` para desactivarlos |
| Recurrencia | Reglas RRULE costosas podían bloquear el servidor | Reglas acotadas, fechas limitadas, tope de candidatos y cálculo con timeout |
| Portal | El flujo SSE no revalidaba la sesión; algunos campos de procesos no compartidos llegaban al cliente | Revalidación en cada evento, límites de conexiones y campos filtrados |
| Push | Una suscripción de otra organización se podía reasignar | Responde 409; usuarios desactivados o `CLIENT` pierden sus suscripciones |
| Procesos | Algunas operaciones autorizaban después de bloquear filas; versiones visibles sin revisar las áreas de la instantánea | Autorización antes de bloquear y también sobre la instantánea |
| Flows | Cabeceras de `http_request` (p. ej. `Authorization`) guardadas en texto plano; plantillas en el host de la URL | Cabeceras cifradas y ocultas en la API; host fijo; más bloqueos SSRF |
| Webhooks | Sin límite antes de consultar la base | Límites por IP y por flow, deduplicación en los de Git |
| Historial | Pasos de procesos no legibles mostraban su contenido | Se muestran como "(sin acceso)" sin adjuntos |
| Archivos | Sin cuota de pendientes | Cuota por usuario (429) |
| Transacciones | Transacciones con `FOR UPDATE` sin cierre explícito | Commit/rollback explícito (`finish_tx`) |
| Logs | La URI completa podía incluir tokens | Solo la plantilla de la ruta |

Estas correcciones resuelven además los riesgos de la v0.1.3 descritos en [migracion-rust.md](./migracion-rust.md) (archivos sin control de pertenencia, SVG en línea, registro abierto, token de webhook en la URL y comparado sin tiempo constante).

## Recomendaciones para operar Kimeku

- **Proxy inverso con TLS** (nginx, Caddy…): deja `host = "127.0.0.1"`, usa `public_url` con `https://` (activa `__Host-` y HSTS) y declara el proxy en `trusted_proxies` (p. ej. `["127.0.0.1/32"]`). No pongas redes amplias en `trusted_proxies`: cualquiera desde ellas podría falsificar su IP.
- **Servicio systemd**: crea un usuario de sistema dedicado (`sudo useradd --system --shell /usr/sbin/nologin kimeku`) y ejecuta `sudo kimeku service install --user kimeku`. El comando se niega a correr Kimeku como root y genera la unidad con aislamiento de systemd (`NoNewPrivileges`, `ProtectSystem=strict`, `PrivateTmp`, `PrivateDevices`, `SystemCallFilter=@system-service`, `UMask=0077`, etc.), con escritura solo en `ReadWritePaths`.
- **PostgreSQL**: usa el rol propio que crea `kimeku setup`/`kimeku db create` (no un superusuario), `db_params = "sslmode=require"` (o más estricto) si la base está en otra máquina, y mantén PostgreSQL actualizado.
- **Respaldos**: `kimeku db backup` (archivo `0600`) de forma periódica y antes de cada `kimeku db migrate` o actualización; respalda también `data_dir`, `kimeku.toml` y `secrets.env` (guárdalo aparte: sin `KIMEKU_ENCRYPTION_KEYS` los tokens cifrados no se pueden leer). Prueba la restauración (`kimeku db restore`).
- **Rotación de secretos**: rota periódicamente con `kimeku secrets rotate <session|encryption|database> --restart` (y `kimeku secrets reencrypt --restart` tras rotar `encryption`). Si un secreto se filtró, usa `--force` para cerrar todas las sesiones. Revoca las API keys que no se usen (`kimeku apikey list` / `revoke`) y créalas con `--expires`.
- **Superficie**: deja `open_signup = false`; desactiva `/docs` con `enable_docs = false` si no lo necesitas; ejecuta `kimeku doctor` tras cada cambio de configuración.
- **Varias instancias**: los límites de intentos y de webhooks son por instancia; las tareas programadas usan locks de PostgreSQL para no duplicarse.
