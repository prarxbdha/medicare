import { defineConfig } from "vite";

// Tauri expects a fixed port. TAURI_DEV_HOST is set by `tauri android dev`
// so the phone can reach the dev server over the network.
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: { target: "es2021", outDir: "dist" },
});
