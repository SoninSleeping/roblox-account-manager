import { defineConfig } from "vite";

// Porta fixa: o Tauri espera o dev server nela (ver tauri.conf.json).
export default defineConfig({
  root: "src",
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  // chrome105 = WebView2 no Windows; sem isso o top-level await do
  // index.html quebra o build (target padrão do Vite é es2020).
  build: { outDir: "../dist", emptyOutDir: true, target: "chrome105" },
});
