import { defineConfig, devices } from "@playwright/test";

// 浏览器 e2e（Chromium）：固化 jsdom 永远测不出的真实行为——程序滚动
// 会派发 scroll 事件、真实布局深度、异步 IPC 等待窗口。被测页面走 dev
// mock（生产构建摇树剔除 mock 层，e2e 只能在 dev server 上跑），三个
// URL 开关支撑时序构造：
//   ?radial=1          直开径向菜单窗口（mock 注册监听即补发呼出事件）
//   ?mockDelay=cmd:ms  命中命令的 IPC 响应延后兑现，构造等待期
//   ?mockBulkRecords=N 注入批量深滚数据（剪切板 + scripts 分组资源）
export default defineConfig({
  testDir: "./e2e",
  timeout: 30_000,
  // 文件间并行、文件内串行：每个用例独立浏览器上下文（mock 内存账本
  // 与 localStorage 均按页面隔离），vite dev server 共享无状态冲突。
  fullyParallel: false,
  retries: process.env.CI ? 1 : 0,
  use: {
    baseURL: "http://localhost:5173",
    trace: "retain-on-failure",
  },
  projects: [
    {
      name: "chromium",
      use: { ...devices["Desktop Chrome"] },
    },
  ],
  webServer: {
    command: "pnpm dev",
    url: "http://localhost:5173",
    reuseExistingServer: !process.env.CI,
    timeout: 120_000,
  },
});
