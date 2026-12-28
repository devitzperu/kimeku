# Distribución por npm

Kimeku se instala con `npm install -g @devitzperu/kimeku` (al estilo de n8n), pero lo que se
ejecuta es **un binario nativo**, no Node. Solo Linux por ahora (x64 y arm64).

| Paquete | Contenido |
|---|---|
| `@devitzperu/kimeku` (`npm/kimeku`) | Lanzador `bin/kimeku.js` (Node ≥ 20). Depende **opcionalmente** de los dos paquetes de binarios; npm instala solo el de la arquitectura de la máquina (`os`/`cpu`). |
| `@devitzperu/kimeku-linux-x64` | `bin/kimeku` para x86_64 |
| `@devitzperu/kimeku-linux-arm64` | `bin/kimeku` para aarch64 |

El lanzador busca el binario del paquete de su arquitectura y lo ejecuta con los mismos
argumentos y la misma entrada/salida; reenvía las señales (Ctrl+C, `SIGTERM` de systemd) y
devuelve el mismo código de salida. Si falta el paquete (instalación con `--omit=optional`) o el
sistema no es Linux, explica qué hacer. `KIMEKU_BINARY_PATH=/ruta/al/kimeku` permite usar un
binario descargado a mano.

## Binarios: musl estático

Los binarios se compilan para `x86_64-unknown-linux-musl` y `aarch64-unknown-linux-musl`
(enlazado estático, sin dependencias del sistema), así que **un solo paquete por arquitectura
funciona en cualquier distribución** (Ubuntu, Debian, RHEL, Alpine…), sin requisito de versión
de glibc. Las dependencias con código C (`aws-lc-sys` de rustls, `ring`) compilan para musl con
`cargo-zigbuild` (zig como compilador de C y enlazador).

## Publicar una versión

La publicación la hace `.github/workflows/release.yml` y **solo se dispara con un tag `v*`**:

1. Sube la versión del workspace en `Cargo.toml` (`[workspace.package] version`) y haz commit.
   El workflow falla si el tag no coincide.
2. Crea y sube el tag: `git tag v0.2.0 && git push origin v0.2.0`.
   Un sufijo (`v0.2.1-rc.1`) publica en npm con la etiqueta `next` y marca el GitHub Release
   como *pre-release*; sin sufijo, con `latest`.
3. El workflow compila el frontend (`web/dist`, embebido en el binario), ejecuta los tests en
   x86_64 contra PostgreSQL 18, compila los dos binarios musl, ejecuta
   `npm/scripts/prepare-release.sh <versión>` y publica los tres paquetes
   (`npm publish --access public --provenance`, primero los binarios y después el lanzador).
   Por último crea el GitHub Release con los binarios y `SHA256SUMS`.

Requisitos en GitHub: el secreto `NPM_TOKEN` (token de automatización de npm con permiso de
publicación en el scope `@devitzperu`) disponible para el entorno `release`.

### `npm/scripts/prepare-release.sh <versión>`

- Pone la versión en los tres `package.json` (también en las `optionalDependencies`).
- Copia los binarios a `npm/kimeku-linux-*/bin/kimeku` (0755): por defecto desde
  `target/<triple>/release/kimeku`, o desde `KIMEKU_BIN_X64` / `KIMEKU_BIN_ARM64`.
  Con `REQUIRE_ALL_BINARIES=1` falla si falta alguno.
- Copia `README.md`, `LICENSE` y `LICENSE_EE.md` a los paquetes.
- Comprueba con `file` que cada binario sea de su arquitectura y, en la del equipo, que
  `kimeku --version` coincida con la versión.

### Publicación manual (emergencia)

```bash
rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
(cd web && bun install --frozen-lockfile && bun run build)
cargo zigbuild --release --locked -p kimeku-cli --target x86_64-unknown-linux-musl
cargo zigbuild --release --locked -p kimeku-cli --target aarch64-unknown-linux-musl
REQUIRE_ALL_BINARIES=1 npm/scripts/prepare-release.sh 0.2.0
for p in kimeku-linux-x64 kimeku-linux-arm64 kimeku; do (cd npm/$p && npm publish --access public); done
```

### Probar los paquetes en local

```bash
cargo build --release -p kimeku-cli        # o el binario musl
npm/scripts/prepare-release.sh 0.2.0-dev   # KIMEKU_BIN_X64=target/release/kimeku si no es musl
mkdir -p /tmp/kimeku-npm && cd /tmp/kimeku-npm
npm pack /ruta/a/kimeku/npm/kimeku-linux-x64 /ruta/a/kimeku/npm/kimeku
npm install -g --prefix /tmp/kimeku-npm/prefix ./devitzperu-kimeku-linux-x64-*.tgz ./devitzperu-kimeku-0*.tgz
/tmp/kimeku-npm/prefix/bin/kimeku --version
```

Los binarios, licencias copiadas y tarballs están en `npm/.gitignore`: nunca se versionan.
Después de probar en local, deshaz el cambio de versión de los `package.json` si no vas a publicar.
