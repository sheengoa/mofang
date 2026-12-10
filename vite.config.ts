import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
    watch: {
      ignored: ["**/src-tauri/**"],
    },
    fs: {
      allow: ["."],
      deny: ["**/src-tauri/target/**"],
    },
  },
  optimizeDeps: {
    exclude: ["src-tauri"],
    entries: ["./src/main.tsx"],
  },
  test: {
    // 单测收 src/（jsdom 组件与守卫测试）与 extension/src/ 纯逻辑（配对
    // 码 / 媒体地址分类）；e2e/ 是 Playwright 领地，由 pnpm test:e2e 独立
    // 运行（默认 include 会把 *.spec.ts 双跑）。
    include: [
      "src/**/*.{test,spec}.?(c|m)[jt]s?(x)",
      "extension/src/**/*.test.ts",
    ],
  },
});
