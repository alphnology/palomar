import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  server: {
    port: 5173,
    strictPort: true,
    proxy: {
      "^/v[0-9]+\\.[0-9]+/": { target: "http://127.0.0.1:4590" },
      "/_media": { target: "http://127.0.0.1:4590" },
      "/_emulator": { target: "http://127.0.0.1:4590", ws: true },
    },
  },
  build: { outDir: "dist", emptyOutDir: true },
  test: { environment: "node", include: ["src/**/*.test.ts"] },
});
