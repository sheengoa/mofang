// @vitest-environment jsdom
// 资源库选择浮层的缩略图预览回归：点缩略图开灯箱（文本读库内截断预览、
// 非文本元信息卡 + 系统打开），Esc 关闭；缩略图点击不触发行的「挂靠/选择」，
// 行其余区域点击仍走 onPick。后端命令与媒体资产域方法全 mock。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../../i18n";

const { invokeMock, readTextPreviewMock, openResourceFileMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  readTextPreviewMock: vi.fn(),
  openResourceFileMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: unknown) => invokeMock(cmd, args),
}));

vi.mock("../../../domain/mediaAssets", () => ({
  readResourceTextPreview: readTextPreviewMock,
  openResourceFile: openResourceFileMock,
  getResourceFileThumbnail: vi.fn(async () => ""),
  getImageThumbnail: vi.fn(async () => ""),
  loadResourceVideoPoster: vi.fn(async () => ""),
  saveResourceVideoPoster: vi.fn(async () => {}),
  getStoragePath: vi.fn(async () => ""),
}));

import ProjectFilePickerDialog from "./ProjectFilePickerDialog";

const fileRecord = (id: string, path: string) => ({
  id,
  type: "file",
  content: path,
  resource_path: path,
  source_app: "",
  created_at: "2026-11-19 00:00:00",
});

describe("ProjectFilePickerDialog 缩略图预览", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "list_resource_groups") return [];
      if (cmd === "get_resource_library_path") return "C:/lib";
      if (cmd === "list_clipboard_records") {
        return [fileRecord("r1", "C:/lib/notes.txt"), fileRecord("r2", "C:/lib/tool.exe")];
      }
      return undefined;
    });
    readTextPreviewMock.mockReset().mockResolvedValue({ content: "hello", truncated: false });
    openResourceFileMock.mockReset().mockResolvedValue(undefined);
  });

  afterEach(cleanup);

  it("文本文件：点缩略图开灯箱读预览，Esc 关闭；缩略图点击不触发挂靠", async () => {
    const onPick = vi.fn();
    render(<ProjectFilePickerDialog title="从资源库选择" onPick={onPick} onClose={() => {}} />);

    fireEvent.click(await screen.findByRole("button", { name: "点击预览 · notes.txt" }));

    expect(readTextPreviewMock).toHaveBeenCalledWith("C:/lib/notes.txt");
    const dialog = await screen.findByRole("dialog", { name: "notes.txt" });
    await waitFor(() => {
      expect(document.querySelector(".project-picker-preview-text")?.textContent).toBe("hello");
    });

    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.queryByRole("dialog", { name: "notes.txt" })).toBeNull();
    expect(onPick).not.toHaveBeenCalled();
  });

  it("非文本文件：元信息卡 + 系统应用打开", async () => {
    render(<ProjectFilePickerDialog title="从资源库选择" onPick={() => {}} onClose={() => {}} />);

    fireEvent.click(await screen.findByRole("button", { name: "点击预览 · tool.exe" }));

    expect(readTextPreviewMock).not.toHaveBeenCalled();
    const dialog = await screen.findByRole("dialog", { name: "tool.exe" });
    expect(dialog.textContent).toContain("C:/lib/tool.exe");

    fireEvent.click(screen.getByRole("button", { name: "用系统应用打开" }));
    await waitFor(() => {
      expect(openResourceFileMock).toHaveBeenCalledWith("C:/lib/tool.exe");
    });
  });

  it("行其余区域点击仍走 onPick（挂靠/选择不受影响）", async () => {
    const onPick = vi.fn();
    render(<ProjectFilePickerDialog title="从资源库选择" onPick={onPick} onClose={() => {}} />);

    // 名字与路径两处同文本（<b>/<i>），任一处点击都冒泡到卡片 → onPick
    fireEvent.click((await screen.findAllByText("notes.txt"))[0]);
    expect(onPick).toHaveBeenCalledTimes(1);
    expect(onPick.mock.calls[0][0]).toMatchObject({ filePath: "notes.txt", kind: "text" });
  });
});
