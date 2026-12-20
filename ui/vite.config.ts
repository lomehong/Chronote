import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

// 开发端口取 1431（避开 atoll 的 1430，两个项目的 dev server 可同时开）。
export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1431,
    strictPort: true,
  },
  build: {
    outDir: "dist",
  },
});
