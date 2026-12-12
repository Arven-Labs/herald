import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// Porta fixa: o `devUrl` do `src-tauri/tauri.conf.json` aponta para ela.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  // Porta própria do herald: nodus e warden usam a 1420, e um Vite deles no ar ocuparia a janela.
  server: { port: 1421, strictPort: true },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
  },
});
