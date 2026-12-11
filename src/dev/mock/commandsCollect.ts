// 采集域 mock（2026-12-10）：浏览器扩展采集服务的命令面（规则 28 三方
// 对齐——src 的 invoke、本文件 case、lib.rs generate_handler 三处同改）。
// 内存任务表与真实后端同构：submit 建任务 → collect-task-progress 事件
// （mock 假时钟快放）→ 终态；事件走 db.mockEmit 与真实 emit 同通道。

import { mockEmit, MOCK_NOT_HANDLED } from "./db";

export interface MockCollectTask {
  taskId: string;
  url: string;
  filename: string;
  group: string;
  state: "running" | "done" | "failed";
  phase: string;
  received: number;
  total: number;
  error: string;
  resultPath: string;
  /** done/failed 落定时刻（epoch ms；running 恒 0）——与真实后端字段对齐。 */
  finishedAtMs: number;
}

const mockTasks: MockCollectTask[] = [];
let mockToken = "0189d2c6-9a7b-4c15-8f3e-2a51b6d4e7f8";
const mockPort = 52780;

const emitTask = (task: MockCollectTask) => {
  mockEmit("collect-task-progress", {
    taskId: task.taskId,
    url: task.url,
    filename: task.filename,
    group: task.group,
    state: task.state,
    phase: task.phase,
    received: task.received,
    total: task.total,
    error: task.error,
    resultPath: task.resultPath,
    finishedAtMs: task.finishedAtMs,
  });
};

const settleLater = (task: MockCollectTask) => {
  const total = 1024 * 1024 * 24;
  task.total = total;
  emitTask(task);
  let step = 0;
  const timer = window.setInterval(() => {
    step += 1;
    if (step >= 6) {
      window.clearInterval(timer);
      task.state = "done";
      task.phase = "已完成";
      task.received = total;
      task.resultPath = `${task.group || ""}${task.group ? "/" : ""}${task.filename}`;
      task.finishedAtMs = Date.now();
      emitTask(task);
      return;
    }
    task.received = Math.round((total * step) / 6);
    emitTask(task);
  }, 120);
};

export function handleCollectCommands(cmd: string, args: Record<string, unknown>): unknown {
  switch (cmd) {
    case "get_collect_server_info":
      return { running: true, origin: `http://127.0.0.1:${mockPort}`, port: mockPort, token: mockToken };
    case "regenerate_collect_token": {
      mockToken = `mock-${Math.random().toString(16).slice(2)}-${Date.now()}`;
      return mockToken;
    }
    case "set_collect_port":
      return null;
    case "collect_submit_manual": {
      const url = String(args.url ?? "");
      // 与真实后端同语义的拒绝（错误码前缀是解析器契约，不在 mock 里
      // 手写——前端对无前缀文案走兼容回退，展示一致）。
      if (url.startsWith("blob:") || !(url.startsWith("http://") || url.startsWith("https://"))) {
        throw new Error("仅支持 http(s) 直链与 m3u8/mpd 清单地址");
      }
      const filename = String(args.filename ?? "").trim() || `采集-${Date.now()}`;
      const task: MockCollectTask = {
        taskId: `mock-${Date.now()}-${Math.random().toString(36).slice(2)}`,
        url,
        filename,
        group: String(args.group ?? ""),
        state: "running",
        phase: "下载中",
        received: 0,
        total: 0,
        error: "",
        resultPath: "",
        finishedAtMs: 0,
      };
      mockTasks.unshift(task);
      if (mockTasks.length > 20) mockTasks.pop();
      settleLater(task);
      return { taskId: task.taskId };
    }
    case "collect_recent_tasks":
      return mockTasks.slice(0, 20);
    default:
      return MOCK_NOT_HANDLED;
  }
}
