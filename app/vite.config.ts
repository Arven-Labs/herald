import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

// Porta fixa: o `devUrl` do `src-tauri/tauri.conf.json` aponta para ela.
export default defineConfig({
  plugins: [react(), tailwindcss()],
  clearScreen: false,
  // Porta própria do herald. Lidas nos outros projetos do workspace: nodus e warden 1420 (e 1421 no
  // HMR), anchor 1430, truthid 1425 e 1426. Um Vite deles no ar ocuparia a janela do herald.
  server: { port: 1440, strictPort: true },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test-setup.ts"],
  },
});
