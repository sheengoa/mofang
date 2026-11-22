// @vitest-environment jsdom
// MediaRefCapsule 回归：与新建窗口标记同族的只读引用胶囊——标签按
// [Image|Video|File #N+1] 渲染（index 0 基）、title 收原名与路径、缩略
// 位（图片=资源缩略图、视频=封面帧、文件=mask 图标占位）、点击回调。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/react";
import "../i18n";

const invokeMock = vi.fn(async (cmd?: string, args?: Record<string, unknown>) => {
  void cmd;
  void args;
  return "";
});
vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
}));

const { loadSavedVideoPosterDataUrlMock } = vi.hoisted(() => ({
  loadSavedVideoPosterDataUrlMock: vi.fn(),
}));

vi.mock("../domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: loadSavedVideoPosterDataUrlMock,
  captureVideoPosterFrame: vi.fn(async () => null),
}));

import { MediaRefCapsule } from "./MediaRefCapsule";

describe("MediaRefCapsule", () => {
  beforeEach(() => {
    invokeMock.mockClear();
    loadSavedVideoPosterDataUrlMock.mockReset();
    loadSavedVideoPosterDataUrlMock.mockResolvedValue(null);
  });

  afterEach(cleanup);

  it("图片胶囊：标签 [Image #1]、title 收路径，缩略图命中后渲染 <img>", async () => {
    const invokeArgs: Record<string, unknown>[] = [];
    invokeMock.mockImplementation(async (cmd?: string, args?: Record<string, unknown>) => {
      void cmd;
      if (args) invokeArgs.push(args);
      return "aGVsbG8=";
    });
    const onOpen = vi.fn();
    const { container } = render(
      <MediaRefCapsule kind="image" index={0} path="C:/库/i.png" onOpen={onOpen} />,
    );
    const capsule = container.querySelector<HTMLElement>(".media-ref-capsule.is-image")!;
    expect(capsule.querySelector(".media-ref-capsule-label")?.textContent).toBe("[Image #1]");
    expect(capsule.getAttribute("title")).toBe("C:/库/i.png");
    // 缩略图经 getResourceFileThumbnail（base64 PNG → dataURL）异步到位。
    await vi.waitFor(() => {
      expect(capsule.querySelector(".media-ref-capsule-thumb img")).toBeTruthy();
    });
    fireEvent.click(capsule);
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(invokeArgs.some((args) => args.path === "C:/库/i.png")).toBe(true);
  });

  it("视频胶囊：封面帧账本命中前退 mask 图标，命中后渲染画面帧", async () => {
    loadSavedVideoPosterDataUrlMock.mockResolvedValue("data:image/jpeg;base64,aGVsbG8=");
    const { container } = render(
      <MediaRefCapsule kind="video" index={1} path="C:/库/v.mp4" name="演示.mp4" onOpen={() => {}} />,
    );
    const capsule = container.querySelector<HTMLElement>(".media-ref-capsule.is-video")!;
    expect(capsule.querySelector(".media-ref-capsule-label")?.textContent).toBe("[Video #2]");
    expect(capsule.getAttribute("title")).toBe("演示.mp4 · C:/库/v.mp4");
    await vi.waitFor(() => {
      expect(capsule.querySelector(".media-ref-capsule-thumb img")).toBeTruthy();
    });
  });

  it("文件胶囊：默认 mask 图标占位（缩略位空置），标签 [File #3]", () => {
    const { container } = render(
      <MediaRefCapsule kind="file" index={2} path="C:/库/a.zip" name="a.zip" onOpen={() => {}} />,
    );
    const capsule = container.querySelector<HTMLElement>(".media-ref-capsule.is-file")!;
    expect(capsule.querySelector(".media-ref-capsule-label")?.textContent).toBe("[File #3]");
    expect(capsule.querySelector(".media-ref-capsule-thumb")?.className).toContain("media-ref-capsule-thumb");
    expect(capsule.querySelector(".media-ref-capsule-thumb img")).toBeNull();
  });
});
