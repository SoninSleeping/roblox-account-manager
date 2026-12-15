import { defineConfig } from "vite";

// Porta fixa: o Tauri espera o dev server nela (ver tauri.conf.json).
export default defineConfig({
  root: "src",
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { outDir: "../dist", emptyOutDir: true },
});
