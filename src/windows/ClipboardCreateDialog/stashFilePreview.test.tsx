// @vitest-environment jsdom
// 文件标记灯箱回归：[File #N] 点击展开预览（文本文件读截断预览正文，
// 非文本文件给元信息卡 + 系统应用打开），Esc/× 关闭。编辑器域方法全部
// 经 mediaAssets mock 收口，其余与 AboutSection.test 同组合。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../i18n";

const { readStashTextPreviewMock, openResourceFileMock, getResourceFileThumbnailMock } = vi.hoisted(() => ({
  readStashTextPreviewMock: vi.fn(),
  openResourceFileMock: vi.fn(),
  getResourceFileThumbnailMock: vi.fn(),
}));

// 视频抽帧在 jsdom 无解码器（事件永不回调），打桩立即返回 null——标记
// 缩略保持 mask 图标占位，测试聚焦标记/序列化契约本身。
vi.mock("..domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: vi.fn(async () => null),
  captureVideoPosterFrame: vi.fn(async () => null),
}));

vi.mock("../../domain/mediaAssets", () => ({
  readStashTextPreview: readStashTextPreviewMock,
  openResourceFile: openResourceFileMock,
  getResourceFileThumbnail: getResourceFileThumbnailMock,
  authorizeExternalMedia: vi.fn(async () => undefined),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => ""),
}));

import StashEditor, { type StashFilePreviewLabels } from "./StashEditor";

// jsdom 不实现 innerText（StashEditor 摘要逻辑依赖），用 textContent 等价替身。
Object.defineProperty(HTMLElement.prototype, "innerText", {
  get(this: HTMLElement) {
    return this.textContent ?? "";
  },
  configurable: true,
});

const LABELS: StashFilePreviewLabels = {
  alt: "文件预览",
  open: "用系统应用打开",
  truncated: "大文件仅显示前 1 MB",
  readError: "无法读取文件内容",
  loading: "加载中…",
};

const baseProps = {
  initialImages: [],
  initialVideos: [],
  placeholder: "",
  previewAlt: "图片预览",
  closePreviewLabel: "关闭预览",
  filePreviewLabels: LABELS,
  onChange: () => {},
  onImageError: () => {},
};

describe("StashEditor 文件标记预览", () => {
  beforeEach(() => {
    readStashTextPreviewMock.mockReset();
    openResourceFileMock.mockReset().mockResolvedValue(undefined);
    getResourceFileThumbnailMock.mockReset().mockResolvedValue("");
  });

  afterEach(cleanup);

  it("文本文件：点击标记读预览正文，Esc 关闭", async () => {
    readStashTextPreviewMock.mockResolvedValue({ content: "第一行\n第二行", truncated: false });
    render(
      <StashEditor
        initialContent="[File #1] 正文"
        initialFiles={[{ id: "f1", name: "notes.txt", sourcePath: "C:/tmp/notes.txt" }]}
        {...baseProps}
      />,
    );

    fireEvent.click(screen.getByText("[File #1]"));

    expect(readStashTextPreviewMock).toHaveBeenCalledWith("C:/tmp/notes.txt");
    await waitFor(() => {
      // getByText 默认折叠换行，正文按 pre 的 textContent 原样断言
      const pre = document.querySelector(".clipboard-create-file-preview-text");
      expect(pre?.textContent).toContain("第一行\n第二行");
    });
    expect(screen.getByText("notes.txt")).toBeTruthy();

    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("截断预览：显示截断提示", async () => {
    readStashTextPreviewMock.mockResolvedValue({ content: "前 1 MB 内容", truncated: true });
    render(
      <StashEditor
        initialContent="[File #1]"
        initialFiles={[{ id: "f1", name: "big.log", sourcePath: "C:/tmp/big.log" }]}
        {...baseProps}
      />,
    );

    fireEvent.click(screen.getByText("[File #1]"));

    await waitFor(() => {
      expect(screen.getByText("大文件仅显示前 1 MB")).toBeTruthy();
    });
  });

  it("非文本文件：元信息卡 + 系统应用打开", async () => {
    render(
      <StashEditor
        initialContent="[File #1]"
        initialFiles={[{ id: "f1", name: "installer.exe", sourcePath: "C:/tmp/installer.exe" }]}
        {...baseProps}
      />,
    );

    fireEvent.click(screen.getByText("[File #1]"));

    expect(readStashTextPreviewMock).not.toHaveBeenCalled();
    expect(screen.getByText("installer.exe")).toBeTruthy();
    expect(screen.getByText("C:/tmp/installer.exe")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "用系统应用打开" }));
    await waitFor(() => {
      expect(openResourceFileMock).toHaveBeenCalledWith("C:/tmp/installer.exe");
    });
  });

  it("读取失败：行内报错不白屏", async () => {
    readStashTextPreviewMock.mockRejectedValue(new Error("gone"));
    vi.spyOn(console, "error").mockImplementation(() => {});
    render(
      <StashEditor
        initialContent="[File #1]"
        initialFiles={[{ id: "f1", name: "notes.txt", sourcePath: "C:/tmp/gone.txt" }]}
        {...baseProps}
      />,
    );

    fireEvent.click(screen.getByText("[File #1]"));

    await waitFor(() => {
      expect(screen.getByText("无法读取文件内容")).toBeTruthy();
    });
  });
});
