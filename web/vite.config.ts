/// <reference types="vitest/config" />
import { writeFileSync } from "node:fs"
import { fileURLToPath, URL } from "node:url"
import tailwindcss from "@tailwindcss/vite"
import react from "@vitejs/plugin-react"
import { defineConfig, type Plugin } from "vite"

/** rust-embed necesita que exista `web/dist`; el repo versiona `web/dist/.gitkeep`. */
function keepDistGitkeep(): Plugin {
  return {
    name: "kimeku-keep-dist-gitkeep",
    apply: "build",
    closeBundle() {
      writeFileSync(fileURLToPath(new URL("./dist/.gitkeep", import.meta.url)), "")
    },
  }
}

// El servidor Rust (kimeku-server) embebe `web/dist` y sirve index.html como fallback SPA.
// Su CSP prohíbe scripts inline y orígenes externos: no usar CDNs ni `<script>` inline.
export default defineConfig({
  plugins: [react(), tailwindcss(), keepDistGitkeep()],
  resolve: {
    alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) },
  },
  // PostCSS vacío: Tailwind 4 va por @tailwindcss/vite; no buscar postcss.config.* hacia arriba.
  // Tailwind 4 va por @tailwindcss/vite.
  css: { postcss: {} },
  build: {
    outDir: "dist",
    emptyOutDir: true,
    assetsInlineLimit: 0,
    sourcemap: false,
    chunkSizeWarningLimit: 800,
    modulePreload: { polyfill: false },
    rolldownOptions: {
      output: {
        // Librerías estables en chunks propios: cambian poco y quedan en caché entre versiones.
        codeSplitting: {
          groups: [
            { name: "vendor-react", test: /node_modules[\\/](react|react-dom|scheduler)[\\/]/, priority: 30 },
            { name: "vendor-tanstack", test: /node_modules[\\/]@tanstack[\\/]/, priority: 20 },
            { name: "vendor-ui", test: /node_modules[\\/](@radix-ui|radix-ui|@floating-ui|cmdk|sonner|lucide-react)[\\/]/, priority: 10 },
          ],
        },
      },
    },
  },
  server: {
    port: 5173,
    proxy: {
      "/api": { target: process.env.KIMEKU_DEV_API ?? "http://127.0.0.1:3000", changeOrigin: false },
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    css: false,
    include: ["src/**/*.test.{ts,tsx}"],
  },
})
