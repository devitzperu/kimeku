#!/usr/bin/env bash
# Prepara los paquetes npm de Kimeku para publicar una versión.
#
#   npm/scripts/prepare-release.sh <versión>
#
# - Pone <versión> en los tres package.json (y en las optionalDependencies del lanzador).
# - Copia los binarios ya compilados a npm/kimeku-linux-{x64,arm64}/bin/kimeku (0755).
#   Por defecto los busca en target/<triple>/release/kimeku; se pueden indicar con
#   KIMEKU_BIN_X64 y KIMEKU_BIN_ARM64. Si falta uno, se avisa y ese paquete queda sin binario
#   (npm publish lo rechazaría: ver npm/README.md). Con REQUIRE_ALL_BINARIES=1 es un error.
# - Copia README.md (solo al lanzador), LICENSE y LICENSE_EE.md a cada paquete.
# - Comprueba, si es posible, que cada binario sea de su arquitectura y que
#   `kimeku --version` coincida con <versión>.
#
# No publica nada: eso lo hace el workflow de release (o `npm publish` a mano).
set -euo pipefail

if [[ $# -ne 1 ]]; then
  echo "uso: $0 <versión>   (ej: 0.2.0, 0.2.1-rc.1)" >&2
  exit 2
fi
VERSION="${1#v}"
if ! [[ "$VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?$ ]]; then
  echo "versión no válida: $VERSION (formato semver: 1.2.3 o 1.2.3-rc.1)" >&2
  exit 2
fi

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NPM_DIR="$ROOT/npm"
cd "$ROOT"

# ── Versiones ──
VERSION="$VERSION" NPM_DIR="$NPM_DIR" node -e '
  const fs = require("node:fs")
  const path = require("node:path")
  const { VERSION, NPM_DIR } = process.env
  for (const dir of ["kimeku", "kimeku-linux-x64", "kimeku-linux-arm64"]) {
    const file = path.join(NPM_DIR, dir, "package.json")
    const pkg = JSON.parse(fs.readFileSync(file, "utf8"))
    pkg.version = VERSION
    if (pkg.optionalDependencies) {
      for (const dep of Object.keys(pkg.optionalDependencies)) pkg.optionalDependencies[dep] = VERSION
    }
    fs.writeFileSync(file, JSON.stringify(pkg, null, 2) + "\n")
    console.log(`${pkg.name}@${pkg.version}`)
  }
'

# ── Documentación y licencias ──
cp "$ROOT/README.md" "$NPM_DIR/kimeku/README.md"
for dir in kimeku kimeku-linux-x64 kimeku-linux-arm64; do
  cp "$ROOT/LICENSE" "$NPM_DIR/$dir/LICENSE"
  cp "$ROOT/LICENSE_EE.md" "$NPM_DIR/$dir/LICENSE_EE.md"
done

# ── Binarios ──
HOST_ARCH="$(uname -m)"
missing=0
copy_bin() {
  local arch="$1" triple="$2" src="$3" machine="$4"
  local dest="$NPM_DIR/kimeku-linux-$arch/bin/kimeku"
  if [[ ! -f "$src" ]]; then
    echo "aviso: no hay binario para linux-$arch ($src)" >&2
    missing=1
    return
  fi
  install -m 0755 "$src" "$dest"
  if command -v file >/dev/null 2>&1; then
    local info
    info="$(file -b "$dest")"
    if [[ "$info" != *"$machine"* ]]; then
      echo "error: $dest no parece un binario $machine: $info" >&2
      exit 1
    fi
    echo "linux-$arch: $info"
  fi
  if [[ "$HOST_ARCH" == "$triple" ]]; then
    local got
    got="$("$dest" --version | awk '{print $2}')"
    if [[ "$got" != "$VERSION" ]]; then
      echo "error: el binario linux-$arch informa la versión $got, se esperaba $VERSION (¿actualizaste la versión en Cargo.toml?)" >&2
      exit 1
    fi
  fi
}
copy_bin x64 x86_64 "${KIMEKU_BIN_X64:-$ROOT/target/x86_64-unknown-linux-musl/release/kimeku}" "x86-64"
copy_bin arm64 aarch64 "${KIMEKU_BIN_ARM64:-$ROOT/target/aarch64-unknown-linux-musl/release/kimeku}" "aarch64"

if [[ "$missing" == 1 && "${REQUIRE_ALL_BINARIES:-0}" == 1 ]]; then
  echo "error: faltan binarios (REQUIRE_ALL_BINARIES=1)" >&2
  exit 1
fi
echo "listo: paquetes en $NPM_DIR preparados para $VERSION"
