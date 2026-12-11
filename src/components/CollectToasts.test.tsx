// @vitest-environment jsdom
// 采集 toast：事件推送展示 → done 态 4s 自动消失；主窗重新可见（挂载/
// 获焦）时的补漏拉取——未见过的任务按 finishedAtMs 新鲜度收编，已见
// 过的不复活、超回看窗口的不补。invoke/listen/window 全 mock。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, render, screen, waitFor } from "@testing-library/react";
import "../i18n";

const { invokeMock, listenMock, focusHandlers } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(),
  focusHandlers: [] as Array<(event: { payload: boolean }) => void>,
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: listenMock,
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    onFocusChanged: (handler: (event: { payload: boolean }) => void) => {
      focusHandlers.push(handler);
      return Promise.resolve(() => {
        const index = focusHandlers.indexOf(handler);
        if (index >= 0) focusHandlers.splice(index, 1);
      });
    },
  }),
}));

const { default: CollectToasts } = await import("./CollectToasts");

/** collect-task-progress 的监听器把手（listenMock 捕获）。 */
let emitTask: ((payload: unknown) => void) | null = null;

const TASK_BASE = {
  url: "https://example.com/a.jpg",
  group: "",
  phase: "已完成",
  received: 100,
  total: 100,
  error: "",
};

const doneTask = (taskId: string, finishedAtMs: number, filename = "演示图.png") => ({
  ...TASK_BASE,
  taskId,
  filename,
  state: "done",
  resultPath: `${filename}`,
  finishedAtMs,
});

beforeEach(() => {
  focusHandlers.length = 0;
  emitTask = null;
  invokeMock.mockReset();
  listenMock.mockReset();
  listenMock.mockImplementation(async (_event: string, handler: (e: { payload: unknown }) => void) => {
    emitTask = (payload: unknown) => handler({ payload });
    return () => {};
  });
});

afterEach(() => {
  vi.useRealTimers();
  cleanup();
});

async function renderSettled(): Promise<void> {
  render(<CollectToasts />);
  // 放行挂载期 promise（listen 注册 + collect_recent_tasks 补漏拉取）。
  await act(async () => {
    await Promise.resolve();
    await Promise.resolve();
  });
  await waitFor(() => expect(listenMock).toHaveBeenCalled());
}

describe("CollectToasts · 事件与补漏", () => {
  it("事件推送显示 toast，done 态 4 秒自动消失", async () => {
    invokeMock.mockResolvedValue([]);
    // 先用真实定时器完成挂载（waitFor 依赖真定时器），再切假定时器推
    // 进 4s 自动消失。
    await renderSettled();
    vi.useFakeTimers();

    await act(async () => {
      emitTask?.(doneTask("t-1", Date.now()));
    });
    expect(screen.getByText("演示图.png")).toBeTruthy();
    expect(screen.getByText("未分组 · 已入库")).toBeTruthy();

    await act(async () => {
      vi.advanceTimersByTime(4100);
    });
    expect(screen.queryByText("演示图.png")).toBeNull();
  });

  it("挂载补漏：未见过的完成/进行中任务收编，超出回看窗口的不补", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "collect_recent_tasks") {
        return [
          doneTask("t-fresh", Date.now() - 30_000, "新鲜图.png"),
          doneTask("t-stale", Date.now() - 20 * 60_000, "陈年图.png"),
          { ...doneTask("t-run", 0, "在途图.png"), state: "running", phase: "下载中", total: 0 },
        ];
      }
      return [];
    });
    await renderSettled();

    expect(screen.getByText("新鲜图.png")).toBeTruthy();
    expect(screen.getByText("在途图.png")).toBeTruthy();
    expect(screen.queryByText("陈年图.png")).toBeNull();
  });

  it("获焦兜底拉取：已见过的任务不复活，新任务照常收编", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "collect_recent_tasks") {
        return [doneTask("t-seen", Date.now() - 1000, "已见图.png"), doneTask("t-new", Date.now() - 2000, "补见图.png")];
      }
      return [];
    });
    await renderSettled();
    expect(screen.getByText("补见图.png")).toBeTruthy();

    // 同一任务经事件推过一次后再获焦拉取，不得重复弹出。
    await act(async () => {
      emitTask?.(doneTask("t-seen", Date.now(), "已见图.png"));
    });
    await act(async () => {
      focusHandlers.at(-1)?.({ payload: true });
      await Promise.resolve();
    });
    expect(screen.getAllByText("已见图.png")).toHaveLength(1);
  });
});
