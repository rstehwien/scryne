import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// The renderer is built to static files and loaded with file://, so assets use relative paths.
export default defineConfig({
  base: "./",
  plugins: [react()],
  build: { outDir: "dist", emptyOutDir: true, chunkSizeWarningLimit: 8000 },
  worker: { format: "es" },
});
