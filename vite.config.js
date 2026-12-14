import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// Tauri expects a fixed dev server port (see src-tauri/tauri.conf.json).
const host = process.env.TAURI_DEV_HOST || "127.0.0.1";

export default defineConfig({
  plugins: [svelte()],
  publicDir: "static",
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: process.env.TAURI_DEV_PLATFORM
      ? { protocol: "ws", host, port: 1421 }
      : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
  build: {
    target: "chrome110",
    minify: "oxc",
    sourcemap: false,
    // The lazy-loaded 3D skin viewer (skinview3d + three) is one large
    // chunk by nature; keep the warning for anything else.
    chunkSizeWarningLimit: 600,
  },
});
