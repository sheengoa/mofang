// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useRef } from "react";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../i18n";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

const { useRadialSchedule } = await import("./useRadialSchedule");
const { default: SchedulePanel } = await import("./SchedulePanel");
const { useClipboardStore } = await import("../../stores/clipboardStore");
import type { RadialItem } from "./radialShared";

const baseItem: RadialItem = {
  id: "rec-1",
  content: "全场五折促销文案",
  type: "text",
  previewAvailable: false,
  dragKind: "none",
  dragSource: "clipboard",
};

/** 真实链路挂载：径向动作钮 → useRadialSchedule（payload 快照 + store 创建
 *  → invoke）。与 index.tsx 的接线同构（resetState 经 ref 注入）。 */
function TestHost() {
  const resetStateRef = useRef<() => void>(() => {});
  const { handleScheduleClick, schedulePanelProps } = useRadialSchedule({
    resetStateRef,
    menuVisible: true,
  });
  return (
    <div>
      <button
        data-testid="open-schedule"
        onClick={(event) =>
          handleScheduleClick(baseItem, event.currentTarget.getBoundingClientRect())
        }
      >
        open
      </button>
      {schedulePanelProps && <SchedulePanel {...schedulePanelProps} />}
    </div>
  );
}

function openPanel(): void {
  fireEvent.click(screen.getByTestId("open-schedule"));
}

describe("SchedulePanel（真实链路：动作钮 → hook → store → invoke）", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "create_scheduled_paste") {
        return {
          id: "sched-1",
          payload_kind: "text",
          payload_json: '{"text":"全场五折促销文案"}',
          label: "剪切板 · 全场五折促销文案",
          fire_at_ms: Date.now() + 60_000,
          send_enter: false,
          status: "pending",
          created_at: "2026-01-01T00:00:00+00:00",
          fired_at: "",
        };
      }
      return undefined;
    });
    useClipboardStore.setState({
      records: [
        {
          id: "rec-1",
          type: "text",
          content: "全场五折促销文案",
          source_app: "test",
          created_at: "2026-01-01T00:00:00+00:00",
        },
      ],
    });
  });

  afterEach(cleanup);

  it("preset chip snapshots the record text and creates a +1min task with send off", async () => {
    render(<TestHost />);
    openPanel();
    const before = Date.now();
    fireEvent.click(screen.getByText("+1 分钟"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "create_scheduled_paste",
        expect.objectContaining({
          payloadKind: "text",
          payloadJson: JSON.stringify({ text: "全场五折促销文案" }),
          sendEnter: false,
        }),
      );
    });
    const args = invokeMock.mock.calls.find(
      (call) => call[0] === "create_scheduled_paste",
    )?.[1] as { fireAtMs: number };
    // fireAtMs ≈ 点击时刻 + 60s（±10s 容差覆盖测试执行间隙）。
    expect(args.fireAtMs).toBeGreaterThanOrEqual(before + 50_000);
    expect(args.fireAtMs).toBeLessThanOrEqual(Date.now() + 70_000);
  });

  it("send toggle flows into the created task", async () => {
    render(<TestHost />);
    openPanel();
    // Toggle 复用 Segmented 开/关两段（common.on = 开）。
    fireEvent.click(screen.getByText("开"));
    fireEvent.click(screen.getByText("+5 分钟"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith(
        "create_scheduled_paste",
        expect.objectContaining({ sendEnter: true }),
      );
    });
  });

  it("custom time confirm uses the picked hour/minute", async () => {
    // 默认自定义时刻 = 打开面板的小时 +1 整点——真实时钟落在 23 点段时
    // (23+1)%24=0 触发顺延（面板显示「明天 00:00」），「今天 HH:00」断言
    // 必挂（时钟窗口 flake）。固定系统时钟到 10:30 安全时刻，用例不再随
    // 运行时间漂移；shouldAdvanceTime 让定时器仍随真实时间推进，waitFor
    // 照常工作。
    vi.useFakeTimers({ shouldAdvanceTime: true });
    vi.setSystemTime(new Date(2026, 5, 15, 10, 30, 0));
    try {
      render(<TestHost />);
      openPanel();
      // 默认自定义时刻 = 打开面板的小时 +1 整点（今天 11:00，不会触发顺延）。
      fireEvent.click(screen.getByText(/今天 \d{2}:00/));
      await waitFor(() => {
        expect(invokeMock).toHaveBeenCalledWith(
          "create_scheduled_paste",
          expect.objectContaining({ payloadKind: "text" }),
        );
      });
      const args = invokeMock.mock.calls.find(
        (call) => call[0] === "create_scheduled_paste",
      )?.[1] as { fireAtMs: number };
      expect(new Date(args.fireAtMs).getMinutes()).toBe(0);
    } finally {
      vi.useRealTimers();
    }
  });

  it("create failure surfaces the error inside the panel instead of hiding the menu", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "create_scheduled_paste") throw new Error("定时粘贴时间必须晚于当前时刻");
      return undefined;
    });
    render(<TestHost />);
    openPanel();
    fireEvent.click(screen.getByText("+1 分钟"));
    await waitFor(() => {
      expect(screen.getByText(/定时粘贴时间必须晚于当前时刻/)).toBeTruthy();
    });
    // 面板仍在（菜单未收起）：resetStateRef 未被调用（noop），面板可重试。
    expect(screen.getByTestId("open-schedule")).toBeTruthy();
    expect(screen.getByText("+1 分钟")).toBeTruthy();
  });
});
