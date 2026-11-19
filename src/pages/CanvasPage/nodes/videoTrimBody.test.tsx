// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../../i18n";
import { type CanvasNode } from "../../../stores/canvasStore";
import { useNodeErrors } from "./nodeErrors";
import { VideoToolRuntimeProvider } from "./VideoToolRuntimeProvider";
import { VideoToolBody } from "./VideoToolBody";
import type { NodeProps } from "./types";
import type { VideoToolRuntime } from "./videoToolRuntimeCtx";

// 视频剪辑节点（2026-11-19）Body 三态守卫：空态入口、参数态模式 pill
// （precise 默认选中、切换写 metadata）、执行按钮接运行时、完成态徽标
// 与重执行文案（监视器保持播源片，同音轨节点行为）。

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

const makeNode = (overrides: Partial<CanvasNode> = {}): CanvasNode => ({
  id: "vt1",
  canvas_id: "c1",
  type: "video_trim",
  title: "",
  pos_x: 0,
  pos_y: 0,
  width: null,
  height: null,
  metadata: { kind: "video_trim", video_path: "videos/a.mp4", start_secs: 0, duration_secs: 0, format: "" },
  resource_path: "",
  created_at: "",
  updated_at: "",
  ...overrides,
});

const makeRuntime = (overrides: Partial<VideoToolRuntime> = {}): VideoToolRuntime => ({
  videoTimelines: {},
  videoToolDraft: {},
  setVideoToolDraft: vi.fn(),
  registerVideoEl: vi.fn(),
  getVideoEl: vi.fn(() => null),
  frameBusy: {},
  seekToolTo: vi.fn(),
  rangeToolTo: vi.fn(),
  commitVideoTool: vi.fn(),
  runVideoTool: vi.fn(async () => {}),
  runFrameExtract: vi.fn(async () => {}),
  clearFrameVideo: vi.fn(),
  resetToolSession: vi.fn(),
  ...overrides,
});

const services = {
  pickMedia: vi.fn(),
  clearMedia: vi.fn(),
  upstream: vi.fn(() => null),
  locateNode: vi.fn(),
} as unknown as NodeProps["services"];

const renderBody = (node: CanvasNode, runtime = makeRuntime()) =>
  render(
    <VideoToolRuntimeProvider runtime={runtime}>
      <VideoToolBody node={node} selected={false} pulsing={false} autoHeight={false} scale={1} services={services} />
    </VideoToolRuntimeProvider>,
  );

afterEach(() => {
  cleanup();
  useNodeErrors.setState({ errors: {} });
  invokeMock.mockClear();
});

describe("VideoToolBody 视频剪辑分支", () => {
  it("空态：无模式参数，来源入口按钮可见", () => {
    renderBody(makeNode({ metadata: { kind: "video_trim", video_path: "", start_secs: 0, duration_secs: 0, format: "" } }));
    expect(screen.getByRole("button", { name: "资源库" })).not.toBeNull();
    expect(screen.getByRole("button", { name: "本地文件" })).not.toBeNull();
    expect(screen.queryByText("精确剪")).toBeNull();
  });

  it("参数态：精确剪默认选中，未拖选区显示整段", () => {
    renderBody(makeNode());
    const precise = screen.getByText("精确剪");
    expect(precise.className).toContain("is-on");
    expect(screen.getByText("快速剪").className).not.toContain("is-on");
    expect(screen.getByText("整段")).not.toBeNull();
    expect(screen.getByRole("button", { name: "剪辑导出" })).not.toBeNull();
  });

  it("切快速剪：canvas_update_node 携带 mode=fast", () => {
    renderBody(makeNode());
    fireEvent.click(screen.getByText("快速剪"));
    expect(invokeMock).toHaveBeenCalledWith(
      "canvas_update_node",
      expect.objectContaining({
        id: "vt1",
        metadata: expect.stringContaining('"mode":"fast"'),
      }),
    );
  });

  it("执行剪辑：走运行时 runVideoTool", () => {
    const runtime = makeRuntime();
    renderBody(makeNode(), runtime);
    fireEvent.click(screen.getByRole("button", { name: "剪辑导出" }));
    expect(runtime.runVideoTool).toHaveBeenCalledTimes(1);
    expect(vi.mocked(runtime.runVideoTool).mock.calls[0][0].type).toBe("video_trim");
  });

  it("完成态：已剪辑徽标与重新剪辑按钮，源片保持播放", () => {
    renderBody(makeNode({ resource_path: "clips/out.mp4" }));
    expect(screen.getByText("已剪辑")).not.toBeNull();
    expect(screen.getByText("剪辑 · 0.5s")).not.toBeNull();
    expect(screen.getByRole("button", { name: "重新剪辑" })).not.toBeNull();
  });
});
