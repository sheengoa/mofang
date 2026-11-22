// @vitest-environment jsdom
// ContentPreviewPanel 回归：径向展开预览的媒体段胶囊化（与新建窗口/
// 详情页同族）——image/video/file 段渲染 MediaRefCapsule（编号按出现
// 顺序分族重计），点击开完整预览灯箱；audio 段维持内联播放器；text 段
// 原样；标题栏与关闭钮契约不变。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import "../i18n";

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

vi.mock("../domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: vi.fn(async () => null),
  captureVideoPosterFrame: vi.fn(async () => null),
}));

import { ContentPreviewPanel } from "./ContentPreviewPanel";
import type { RadialPreviewSegment } from "../domain/preview";

const segments: RadialPreviewSegment[] = [
  { type: "text", content: "正文一段" },
  { type: "image", path: "C:/库/i.png" },
  { type: "video", path: "C:/库/v.mp4" },
  { type: "file", path: "C:/库/a.zip", name: "a.zip" },
  { type: "audio", path: "C:/库/a.mp3" },
];

describe("ContentPreviewPanel", () => {
  beforeEach(() => {
    invokeMock.mockClear();
  });

  afterEach(cleanup);

  it("媒体段渲染为引用胶囊（分族编号），文本/音频维持原形态", async () => {
    const { container } = render(
      <ContentPreviewPanel segments={segments} className="radial-menu-preview" onClose={() => {}} />,
    );
    const labels = Array.from(
      container.querySelectorAll<HTMLElement>(".media-ref-capsule .media-ref-capsule-label"),
    ).map((label) => label.textContent);
    expect(labels).toEqual(["[Image #1]", "[Video #1]", "[File #1]"]);
    expect(container.querySelector(".content-preview-text")?.textContent).toBe("正文一段");
    expect(container.querySelector(".content-preview-close")).toBeTruthy();
    // 音频段仍是内联播放器（audio 元素，src 解析异步到位），无音频胶囊先例。
    await vi.waitFor(() => {
      expect(container.querySelector("audio")).toBeTruthy();
    });
  });

  it("点击视频胶囊开完整预览灯箱（文件名条 + video 播放器）", async () => {
    const { container } = render(
      <ContentPreviewPanel segments={segments} className="radial-menu-preview" onClose={() => {}} />,
    );
    fireEvent.click(container.querySelector(".media-ref-capsule.is-video")!);
    const dialog = await screen.findByRole("dialog");
    expect(dialog.querySelector(".media-ref-preview-video-name")?.textContent).toBe("v.mp4");
    // 灯箱在面板内部：面板点击不冒泡（stopPropagation 契约保持）。
  });

  it("segments=null 显示加载态", () => {
    const { container } = render(
      <ContentPreviewPanel segments={null} className="radial-menu-preview" />,
    );
    expect(container.querySelector(".content-preview-loading")).toBeTruthy();
    expect(container.querySelector(".media-ref-capsule")).toBeNull();
  });
});
