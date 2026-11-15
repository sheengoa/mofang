// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../i18n";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

const { default: ScheduledPasteManagerDialog } = await import("./ManagerDialog");

const pendingTask = {
  id: "sched-1",
  payload_kind: "text",
  payload_json: '{"text":"hi"}',
  label: "剪切板 · hi",
  fire_at_ms: Date.now() + 120_000,
  send_enter: false,
  status: "pending",
  created_at: "2026-01-01T00:00:00+00:00",
  fired_at: "",
};

const missedTask = {
  id: "sched-2",
  payload_kind: "phrase",
  payload_json: '{"text":"{{date}} 开播"}',
  label: "快捷输入 · 开场白",
  fire_at_ms: Date.now() - 60_000,
  send_enter: true,
  status: "missed",
  created_at: "2026-01-01T00:00:00+00:00",
  fired_at: "2026-01-01T00:05:00+00:00",
};

describe("ScheduledPasteManagerDialog", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "list_scheduled_pastes") return [pendingTask, missedTask];
      if (command === "create_scheduled_paste") {
        return { ...missedTask, id: "sched-3", status: "pending" };
      }
      return undefined;
    });
  });

  afterEach(cleanup);

  it("renders rows with status labels and pending count badge", async () => {
    render(<ScheduledPasteManagerDialog onClose={() => {}} />);
    await waitFor(() => {
      expect(screen.getByText("剪切板 · hi")).toBeTruthy();
    });
    expect(screen.getByText("快捷输入 · 开场白")).toBeTruthy();
    expect(screen.getByText("1 个待执行")).toBeTruthy();
    expect(screen.getAllByText("待执行").length).toBeGreaterThan(0);
    expect(screen.getByText("已错过")).toBeTruthy();
    // 回车发送标记只出现在 send_enter 任务上。
    expect(screen.getByText("回车发送")).toBeTruthy();
  });

  it("cancel goes through ConfirmDialog then cancels the pending task", async () => {
    render(<ScheduledPasteManagerDialog onClose={() => {}} />);
    await waitFor(() => {
      expect(screen.getByText("剪切板 · hi")).toBeTruthy();
    });
    fireEvent.click(screen.getAllByText("取消")[0]!);
    // 规则 26：一句问 + Hint。「确认」同时命中对话框标题与确认按钮，点按钮。
    expect(screen.getByText("确定要取消这个定时粘贴任务吗？")).toBeTruthy();
    const confirmButton = screen
      .getAllByText("确认")
      .find((el) => el.tagName === "BUTTON");
    expect(confirmButton).toBeTruthy();
    fireEvent.click(confirmButton!);
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("cancel_scheduled_paste", { id: "sched-1" });
    });
  });

  it("reschedule creates a new task from the stored snapshot with the picked preset", async () => {
    render(<ScheduledPasteManagerDialog onClose={() => {}} />);
    await waitFor(() => {
      expect(screen.getByText("快捷输入 · 开场白")).toBeTruthy();
    });
    fireEvent.click(screen.getByText("重新定时"));
    const before = Date.now();
    fireEvent.click(screen.getByText("+5 分钟"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("create_scheduled_paste", {
        payloadKind: "phrase",
        payloadJson: '{"text":"{{date}} 开播"}',
        label: "快捷输入 · 开场白",
        fireAtMs: expect.any(Number),
        sendEnter: true,
      });
    });
    const args = invokeMock.mock.calls.find(
      (call) => call[0] === "create_scheduled_paste",
    )?.[1] as { fireAtMs: number };
    expect(args.fireAtMs).toBeGreaterThanOrEqual(before + 4 * 60_000);
    expect(args.fireAtMs).toBeLessThanOrEqual(Date.now() + 6 * 60_000);
  });

  it("deletes a finished record directly", async () => {
    render(<ScheduledPasteManagerDialog onClose={() => {}} />);
    await waitFor(() => {
      expect(screen.getByText("快捷输入 · 开场白")).toBeTruthy();
    });
    fireEvent.click(screen.getByText("删除记录"));
    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("delete_scheduled_paste", { id: "sched-2" });
    });
  });
});
