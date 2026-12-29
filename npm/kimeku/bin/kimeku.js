#!/usr/bin/env node
// Lanzador de Kimeku: busca el binario del paquete de la plataforma
// (@devitzperu/kimeku-linux-x64 o -arm64, instalado como dependencia opcional) y lo
// ejecuta con los mismos argumentos, la misma entrada/salida y el mismo código de salida.
// Las señales (Ctrl+C, SIGTERM de systemd, ...) se reenvían al binario.
"use strict"

const { spawn } = require("node:child_process")
const fs = require("node:fs")
const os = require("node:os")
const path = require("node:path")

const PACKAGES = {
  x64: "@devitzperu/kimeku-linux-x64",
  arm64: "@devitzperu/kimeku-linux-arm64",
}
const RELEASES = "https://github.com/devitzperu/kimeku/releases"

function fail(message) {
  process.stderr.write(`kimeku: ${message}\n`)
  process.exit(1)
}

function resolveBinary() {
  // Para desarrollo o instalaciones sin las dependencias opcionales.
  const override = process.env.KIMEKU_BINARY_PATH
  if (override) {
    if (!fs.existsSync(override)) fail(`KIMEKU_BINARY_PATH apunta a un archivo que no existe: ${override}`)
    return override
  }
  if (process.platform !== "linux") {
    fail(
      `Kimeku solo está disponible para Linux por ahora (este sistema es ${process.platform}).\n` +
        "Puedes ejecutarlo en un servidor Linux (Ubuntu recomendado) o en WSL2.",
    )
  }
  const pkg = PACKAGES[process.arch]
  if (!pkg) {
    fail(`arquitectura no soportada: ${process.arch} (disponibles: ${Object.keys(PACKAGES).join(", ")})`)
  }
  let pkgJson
  try {
    pkgJson = require.resolve(`${pkg}/package.json`)
  } catch {
    fail(
      `no se encontró el paquete ${pkg} con el binario para linux-${process.arch}.\n` +
        "Suele pasar si se instaló sin dependencias opcionales (--no-optional, --omit=optional\n" +
        "o la opción `optional=false` de npm). Reinstala con:\n" +
        "  npm install -g @devitzperu/kimeku\n" +
        `o descarga el binario desde ${RELEASES} y usa KIMEKU_BINARY_PATH=/ruta/al/kimeku.`,
    )
  }
  const bin = path.join(path.dirname(pkgJson), "bin", "kimeku")
  if (!fs.existsSync(bin)) fail(`el paquete ${pkg} está incompleto: falta ${bin}. Reinstálalo.`)
  try {
    fs.accessSync(bin, fs.constants.X_OK)
  } catch {
    // Algunos gestores de paquetes pierden el bit de ejecución.
    try {
      fs.chmodSync(bin, 0o755)
    } catch {
      fail(`${bin} no es ejecutable y no se pudo corregir (prueba: chmod +x ${bin})`)
    }
  }
  try {
    const own = require("../package.json").version
    const theirs = require(pkgJson).version
    if (own !== theirs) {
      process.stderr.write(`kimeku: aviso: el lanzador es ${own} pero el binario es ${theirs}; reinstala el paquete.\n`)
    }
  } catch {
    // Solo informativo.
  }
  return bin
}

const bin = resolveBinary()
const child = spawn(bin, process.argv.slice(2), { stdio: "inherit" })

// SIGUSR1 no: Node lo reserva para el depurador.
const SIGNALS = ["SIGINT", "SIGTERM", "SIGHUP", "SIGQUIT", "SIGUSR2"]
const forward = (signal) => {
  if (child.exitCode === null && child.signalCode === null) child.kill(signal)
}
for (const signal of SIGNALS) process.on(signal, forward)

child.on("error", (err) => {
  if (err.code === "ENOENT" || err.code === "ENOEXEC") {
    fail(`no se pudo ejecutar ${bin} (${err.code}). ¿Es el binario de otra arquitectura?`)
  }
  fail(`no se pudo ejecutar ${bin}: ${err.message}`)
})

child.on("exit", (code, signal) => {
  for (const s of SIGNALS) process.removeListener(s, forward)
  if (signal) {
    // Termina con la misma señal para que quien nos lanzó vea el mismo resultado.
    process.kill(process.pid, signal)
    // Por si la señal no termina el proceso: código convencional 128 + número de señal.
    setTimeout(() => process.exit(128 + (os.constants.signals[signal] ?? 0)), 200)
    return
  }
  process.exit(code ?? 1)
})
