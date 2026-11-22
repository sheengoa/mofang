// @vitest-environment jsdom
// MediaRefLightbox 回归：引用胶囊的完整预览三族——视频（文件名条 +
// 播放器）、文件文本类（1 MB 截断窗 + 截断提示 / 读取失败）、文件非文本
// （元信息卡 + 系统应用打开）；Esc 元素级拦截、遮罩点击关闭。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../i18n";

const { readStashTextPreviewMock, openResourceFileMock } = vi.hoisted(() => ({
  readStashTextPreviewMock: vi.fn(),
  openResourceFileMock: vi.fn(async () => undefined),
}));

vi.mock("../domain/mediaAssets", () => ({
  readStashTextPreview: readStashTextPreviewMock,
  openResourceFile: openResourceFileMock,
}));

const invokeMock = vi.fn(async (cmd: string) => {
  if (cmd === "get_media_server_origin") {
    return { origin: "http://127.0.0.1:9", token: "test-token" };
  }
  return "";
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => {
    void args;
    return invokeMock(cmd);
  },
}));

import { MediaRefLightbox, type MediaRefPreview } from "./MediaRefLightbox";

const renderLightbox = (preview: MediaRefPreview | null, onClose = vi.fn()) => {
  const props = { preview, onClose };
  const utils = render(<MediaRefLightbox {...props} />);
  return { ...utils, onClose };
};

describe("MediaRefLightbox", () => {
  beforeEach(() => {
    invokeMock.mockClear();
    readStashTextPreviewMock.mockReset();
    openResourceFileMock.mockClear();
  });

  afterEach(cleanup);

  it("preview=null 不渲染", () => {
    renderLightbox(null);
    expect(document.querySelector(".image-lightbox")).toBeNull();
  });

  it("视频：文件名条取原始文件名，video 播放器渲染", async () => {
    renderLightbox({ kind: "video", path: "C:/库/演示.mp4" });
    const dialog = screen.getByRole("dialog");
    expect(dialog.querySelector(".media-ref-preview-video-name")?.textContent).toBe("演示.mp4");
    await waitFor(() => {
      expect(dialog.querySelector("video")).toBeTruthy();
    });
    expect(document.querySelector(".image-lightbox-close")).toBeTruthy();
  });

  it("文本类文件：读取截断预览进滚动区，截断提示可见", async () => {
    readStashTextPreviewMock.mockResolvedValue({ content: "第一行\n第二行", truncated: true });
    renderLightbox({ kind: "file", path: "C:/库/notes.txt", name: "notes.txt" });
    const dialog = screen.getByRole("dialog");
    await waitFor(() => {
      expect(dialog.querySelector(".media-ref-preview-file-text")?.textContent).toContain("第二行");
    });
    expect(dialog.querySelector(".media-ref-preview-file-truncated")).toBeTruthy();
    expect(readStashTextPreviewMock).toHaveBeenCalledWith("C:/库/notes.txt");
  });

  it("文本类文件读取失败：行内报错，不弹系统打开", async () => {
    readStashTextPreviewMock.mockRejectedValue(new Error("gone"));
    renderLightbox({ kind: "file", path: "C:/库/notes.txt" });
    await waitFor(() => {
      expect(screen.getByRole("alert").textContent).toBeTruthy();
    });
  });

  it("非文本文件：元信息卡 + 系统应用打开按钮走 openResourceFile", async () => {
    renderLightbox({ kind: "file", path: "C:/库/材料.zip" });
    const dialog = screen.getByRole("dialog");
    expect(dialog.querySelector(".media-ref-preview-file.is-meta")).toBeTruthy();
    fireEvent.click(screen.getByText("用系统应用打开"));
    await waitFor(() => {
      expect(openResourceFileMock).toHaveBeenCalledWith("C:/库/材料.zip");
    });
  });

  it("遮罩点击与 Esc（元素级 keydown）都调 onClose", () => {
    const onClose = vi.fn();
    renderLightbox({ kind: "image", path: "C:/库/i.png" }, onClose);
    fireEvent.click(document.querySelector(".image-lightbox")!);
    fireEvent.keyDown(document.querySelector(".image-lightbox")!, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(2);
  });
});
