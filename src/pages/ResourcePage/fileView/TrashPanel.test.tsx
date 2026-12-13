// @vitest-environment jsdom
// 守护测试：回收站单条「彻底删除」必须经确认弹窗。它与「清空回收站 /
// 批量彻底删除」同为不可逆操作，此前是三处删除入口里唯一直接执行的。
// 钉住：点行内按钮只开确认框（确认前不 invoke purge）、确认后才执行、
// 取消不执行。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../../i18n";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

const { TrashPanel } = await import("./TrashPanel");

const trashItem = {
  id: "trash-1",
  file_name: "demo.md",
  original_group: "参考",
  original_path: "D:/lib/参考/demo.md",
  trashed_at: "2026-12-01T10:00:00Z",
  has_attachments: false,
  has_file: true,
};

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "list_trash_items") return [trashItem];
    return undefined;
  });
});

// vitest 未开 globals，testing-library 的自动清理不生效，需手动卸载。
afterEach(cleanup);

describe("TrashPanel 单条彻底删除确认", () => {
  it("点行内「彻底删除」先出确认框，确认后才执行 purge", async () => {
    render(<TrashPanel onBack={() => {}} />);
    await waitFor(() => {
      expect(screen.getByText("demo.md")).toBeTruthy();
    });
    expect(invokeMock).not.toHaveBeenCalledWith("purge_trash_items", expect.anything());

    fireEvent.click(screen.getByText("彻底删除"));

    // 确认框出现（规则 26：主句单句问句，细节在 hint 小字），此刻仍未执行。
    expect(screen.getByText("确定彻底删除「demo.md」吗？")).toBeTruthy();
    expect(invokeMock).not.toHaveBeenCalledWith("purge_trash_items", expect.anything());

    // 「确认」同时命中对话框标题与确认按钮，点按钮。
    const confirmButton = screen
      .getAllByText("确认")
      .find((el) => el.tagName === "BUTTON");
    expect(confirmButton).toBeTruthy();
    fireEvent.click(confirmButton!);

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("purge_trash_items", { ids: ["trash-1"] });
    });
  });

  it("取消确认框不执行 purge", async () => {
    render(<TrashPanel onBack={() => {}} />);
    await waitFor(() => {
      expect(screen.getByText("demo.md")).toBeTruthy();
    });

    fireEvent.click(screen.getByText("彻底删除"));
    const cancelButton = screen
      .getAllByText("取消")
      .find((el) => el.tagName === "BUTTON");
    expect(cancelButton).toBeTruthy();
    fireEvent.click(cancelButton!);

    await new Promise<void>((resolve) => window.setTimeout(resolve, 0));
    expect(screen.queryByText("确定彻底删除「demo.md」吗？")).toBeNull();
    expect(invokeMock).not.toHaveBeenCalledWith("purge_trash_items", expect.anything());
  });
});
