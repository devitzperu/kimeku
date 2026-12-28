/**
 * Genera `src/api/schema.d.ts` desde `openapi.json` con openapi-typescript.
 *
 * openapi-typescript 7 usa la API JS del compilador (`ts.factory`), que TypeScript 7
 * (compilador nativo en Go) ya no expone. Por eso este script redirige el import
 * `typescript` a `typescript5` (alias npm de TypeScript 5.x, solo para generar código).
 * El proyecto se comprueba con TypeScript 7 (`bun run typecheck`).
 */
import { plugin } from "bun"
import { createRequire } from "node:module"
import { readFile, writeFile } from "node:fs/promises"
import { resolve } from "node:path"

const require = createRequire(import.meta.url)
const ts5 = require.resolve("typescript5")

plugin({
  name: "typescript5-alias",
  setup(build) {
    build.onResolve({ filter: /^typescript$/ }, () => ({ path: ts5 }))
  },
})

const root = resolve(import.meta.dir, "..")
const input = resolve(root, process.argv[2] ?? "openapi.json")
const output = resolve(root, process.argv[3] ?? "src/api/schema.d.ts")

const { default: openapiTS, astToString } = await import("openapi-typescript")
const spec = JSON.parse(await readFile(input, "utf8"))
const ast = await openapiTS(spec, { alphabetize: true })
const header = "// Generado por `bun run gen:api-types` desde openapi.json. No editar a mano.\n\n"
await writeFile(output, header + astToString(ast))
console.log(`✓ ${output}`)
