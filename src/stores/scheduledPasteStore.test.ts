import { beforeEach, describe, expect, it, vi } from "vitest";
import type { ScheduledPasteTask } from "./scheduledPasteStore";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(),
}));

const { useScheduledPasteStore } = await import("./scheduledPasteStore");

const baseTask: ScheduledPasteTask = {
  id: "sched-1",
  payload_kind: "text",
  payload_json: '{"text":"hi"}',
  label: "剪切板 · hi",
  fire_at_ms: 1700000000000,
  send_enter: false,
  status: "pending",
  created_at: "2026-01-01T00:00:00+00:00",
  fired_at: "",
};

describe("scheduledPasteStore", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    useScheduledPasteStore.setState({ tasks: [], loading: false, loadedOnce: false });
  });

  it("loads tasks from the list command", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "list_scheduled_pastes") return [baseTask];
      return undefined;
    });
    await useScheduledPasteStore.getState().loadTasks();
    expect(invokeMock).toHaveBeenCalledWith("list_scheduled_pastes");
    expect(useScheduledPasteStore.getState().tasks).toHaveLength(1);
    expect(useScheduledPasteStore.getState().loadedOnce).toBe(true);
  });

  it("keeps load failures non-fatal and marks loadedOnce", async () => {
    const errorSpy = vi.spyOn(console, "error").mockImplementation(() => {});
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "list_scheduled_pastes") throw new Error("boom");
      return undefined;
    });
    await useScheduledPasteStore.getState().loadTasks();
    expect(useScheduledPasteStore.getState().tasks).toHaveLength(0);
    expect(useScheduledPasteStore.getState().loadedOnce).toBe(true);
    errorSpy.mockRestore();
  });

  it("creates tasks with camelCase args and prepends locally", async () => {
    const created = { ...baseTask, id: "sched-2" };
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "create_scheduled_paste") return created;
      return undefined;
    });
    const task = await useScheduledPasteStore.getState().createTask({
      payloadKind: "text",
      payloadJson: '{"text":"hi"}',
      label: "剪切板 · hi",
      fireAtMs: 1700000000000,
      sendEnter: false,
    });
    expect(invokeMock).toHaveBeenCalledWith("create_scheduled_paste", {
      payloadKind: "text",
      payloadJson: '{"text":"hi"}',
      label: "剪切板 · hi",
      fireAtMs: 1700000000000,
      sendEnter: false,
    });
    expect(task.id).toBe("sched-2");
    expect(useScheduledPasteStore.getState().tasks[0].id).toBe("sched-2");
  });

  it("create failures surface to the caller without touching state", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "create_scheduled_paste") throw new Error("时间必须晚于当前时刻");
      return undefined;
    });
    await expect(
      useScheduledPasteStore.getState().createTask({
        payloadKind: "text",
        payloadJson: '{"text":"hi"}',
        label: "x",
        fireAtMs: 1,
        sendEnter: false,
      }),
    ).rejects.toThrow("时间必须晚于当前时刻");
    expect(useScheduledPasteStore.getState().tasks).toHaveLength(0);
  });

  it("cancel marks the task locally and delete removes it", async () => {
    useScheduledPasteStore.setState({ tasks: [baseTask] });
    await useScheduledPasteStore.getState().cancelTask("sched-1");
    expect(invokeMock).toHaveBeenCalledWith("cancel_scheduled_paste", { id: "sched-1" });
    expect(useScheduledPasteStore.getState().tasks[0].status).toBe("cancelled");

    await useScheduledPasteStore.getState().deleteTask("sched-1");
    expect(invokeMock).toHaveBeenCalledWith("delete_scheduled_paste", { id: "sched-1" });
    expect(useScheduledPasteStore.getState().tasks).toHaveLength(0);
  });
});
