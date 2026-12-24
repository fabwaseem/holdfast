// SPDX-License-Identifier: AGPL-3.0-only
// Copyright (C) 2026 Waseem Anjum
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": new URL("./src", import.meta.url).pathname.replace(/^\/(\w:)/, "$1") } },
  clearScreen: false,
  server: {
    host: "127.0.0.1",
    port: 1439,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/.fixtures/**", "**/docs/**"] },
  },
  build: { target: "chrome120", chunkSizeWarningLimit: 900 },
});
