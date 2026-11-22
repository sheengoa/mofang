// @vitest-environment jsdom
// ContentPreviewPanel 回归：径向展开预览的媒体段胶囊化 + 段落流（与新建
// 窗口/详情页同族同排布）——image/video/file 段渲染 MediaRefCapsule（编号
// 按出现顺序分族重计）并内联到文本行原位置（不再逐段独占一行），点击开
// 完整预览灯箱；audio 段维持内联播放器；标题栏与关闭钮契约不变。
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
  { type: "text", content: "行中说明\n次行说明" },
  { type: "audio", path: "C:/库/a.mp3" },
];

describe("ContentPreviewPanel", () => {
  beforeEach(() => {
    invokeMock.mockClear();
  });

  afterEach(cleanup);

  it("媒体段渲染为引用胶囊（分族编号）并内联进文本行（段落流）", async () => {
    const { container } = render(
      <ContentPreviewPanel segments={segments} className="radial-menu-preview" onClose={() => {}} />,
    );
    const labels = Array.from(
      container.querySelectorAll<HTMLElement>(".media-ref-capsule .media-ref-capsule-label"),
    ).map((label) => label.textContent);
    expect(labels).toEqual(["[Image #1]", "[Video #1]", "[File #1]"]);
    // 段落流：text 按换行拆行，媒体胶囊落在行内（与详情页混排同排布）。
    // 本组切段 → 2 行：行0 = 正文一段 + 图/视/文件胶囊 + 行中说明；
    // 行1 = 次行说明 + 内联音频。
    const lines = Array.from(container.querySelectorAll<HTMLElement>(".content-preview-line"));
    expect(lines.length).toBe(2);
    expect(lines[0]?.textContent).toContain("正文一段");
    expect(lines[0]?.textContent).toContain("行中说明");
    expect(lines[0]?.querySelector(".content-preview-ref .media-ref-capsule.is-image")).toBeTruthy();
    expect(lines[0]?.querySelector(".media-ref-capsule.is-file")).toBeTruthy();
    expect(lines[1]?.textContent).toContain("次行说明");
    expect(container.querySelector(".content-preview-close")).toBeTruthy();
    // 音频段仍是内联播放器（audio 元素，src 解析异步到位），无音频胶囊先例。
    await vi.waitFor(() => {
      expect(lines[1]?.querySelector(".content-preview-audio audio")).toBeTruthy();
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

  it("单音频文档直出块级播放器（进度条不收缩），不渲染胶囊", async () => {
    const { container } = render(
      <ContentPreviewPanel
        segments={[{ type: "audio", path: "C:/库/solo.mp3" }]}
        className="radial-menu-preview"
      />,
    );
    // 播放器元素随媒体地址解析异步挂载；壳必须是块级（inline 壳收缩进度条）。
    await vi.waitFor(() => {
      const shell = container.querySelector(".content-preview-media");
      expect(shell).toBeTruthy();
      expect(getComputedStyle(shell!).display).toBe("block");
      expect(shell!.querySelector("audio")).toBeTruthy();
    });
    expect(container.querySelector(".media-ref-capsule")).toBeNull();
  });

  it("segments=null 显示加载态", () => {
    const { container } = render(
      <ContentPreviewPanel segments={null} className="radial-menu-preview" />,
    );
    expect(container.querySelector(".content-preview-loading")).toBeTruthy();
    expect(container.querySelector(".media-ref-capsule")).toBeNull();
  });
});
