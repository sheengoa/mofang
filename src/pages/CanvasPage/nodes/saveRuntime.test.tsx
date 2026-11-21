// @vitest-environment jsdom
import { act, cleanup, render, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useEffect } from "react";

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

import { useCanvasStore, type CanvasConnection, type CanvasNode } from "../../../stores/canvasStore";
import { SaveRuntimeProvider } from "./saveRuntime";
import { useSaveRuntime, type SaveRuntime } from "./saveRuntimeCtx";

// 自动保存管线行为（2026-11-21 用户定案：详情只作用于下一批产物）：
// 改基名/分组不重存现有产物；产物换批（重新抽取/再生成）按当前详情
// 保存；存量 JSON 指纹按路径部分兼容不冗余重存。纯函数侧见
// saveTarget.test.ts，这里验证 Provider effect 的真实接线。

const P1 = "C:/cache/canvas-gen/uuid-a.mp3";
const P2 = "C:/cache/canvas-gen/5852f279-294c-408e-979f-825c26545043.mp3";

const makeExtractNode = (resourcePath: string): CanvasNode => ({
  id: "ext1",
  canvas_id: "c1",
  type: "video_extract_audio",
  title: "",
  pos_x: 0,
  pos_y: 0,
  width: null,
  height: null,
  metadata: { kind: "video_extract_audio", video_path: "v.mp4", format: "mp3", start_secs: 0, duration_secs: 0 },
  resource_path: resourcePath,
  created_at: "2026-11-21T00:00:00Z",
  updated_at: "2026-11-21T00:00:00Z",
});

const makeSaveNode = (overrides: Partial<CanvasNode> = {}): CanvasNode => ({
  id: "sv1",
  canvas_id: "c1",
  type: "save_audio",
  title: "",
  pos_x: 300,
  pos_y: 0,
  width: null,
  height: null,
  metadata: {
    kind: "save_audio",
    status: "",
    error: "",
    target: "",
    saved_path: "",
    auto_target: "library",
    auto_dir: "",
    auto_group: "合颂",
    auto_name: "",
    auto_state: "",
    auto_error: "",
    auto_fingerprint: "",
  },
  resource_path: "",
  created_at: "2026-11-21T00:00:00Z",
  updated_at: "2026-11-21T00:00:00Z",
  ...overrides,
});

const makeConn = (): CanvasConnection => ({
  id: "w1",
  canvas_id: "c1",
  from_node: "ext1",
  to_node: "sv1",
  to_port: "",
  created_at: "2026-11-21T00:00:00Z",
});

const saveNodeOf = (): CanvasNode =>
  useCanvasStore.getState().nodes.find((node) => node.id === "sv1") as CanvasNode;

const saves = (): Array<Record<string, unknown>> =>
  invokeMock.mock.calls
    .filter(([cmd]) => cmd === "canvas_save_to_library")
    .map(([, args]) => args as Record<string, unknown>);

let runtimeRef: { current: SaveRuntime | null };
const RuntimeGrab = () => {
  const runtime = useSaveRuntime();
  useEffect(() => {
    runtimeRef.current = runtime;
  }, [runtime]);
  return null;
};

const mountPipeline = () => {
  render(
    <SaveRuntimeProvider>
      <RuntimeGrab />
    </SaveRuntimeProvider>,
  );
};

beforeEach(() => {
  invokeMock.mockReset();
  const nodeDb = new Map<string, CanvasNode>();
  for (const node of [makeExtractNode(P1), makeSaveNode()]) nodeDb.set(node.id, node);
  invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === "canvas_update_node") {
      const node = nodeDb.get(args?.id as string);
      if (!node) throw new Error(`unknown node ${args?.id}`);
      const next: CanvasNode = {
        ...node,
        title: (args?.title as string | null) ?? node.title,
        resource_path: (args?.resourcePath as string | null) ?? node.resource_path,
        metadata: args?.metadata ? (JSON.parse(args.metadata as string) as CanvasNode["metadata"]) : node.metadata,
        updated_at: "2026-11-21T00:00:01Z",
      };
      nodeDb.set(next.id, next);
      return next;
    }
    if (cmd === "canvas_save_to_library") {
      return { file_path: "合颂/产物.mp3", kind: "audio", name: "产物.mp3" };
    }
    return null;
  });
  useCanvasStore.setState({
    nodes: [...nodeDb.values()],
    connections: [makeConn()],
  });
  runtimeRef = { current: null };
});

afterEach(() => {
  cleanup();
});

describe("SaveRuntimeProvider（详情只作用于下一批产物）", () => {
  it("产物已保存后改基名：不重存现有产物", async () => {
    // 首刷即视为已保存（指纹 = 当前产物路径）
    useCanvasStore.setState({
      nodes: [makeExtractNode(P1), makeSaveNode({
        metadata: {
          kind: "save_audio", status: "", error: "", target: "", saved_path: "",
          auto_target: "library", auto_dir: "", auto_group: "合颂", auto_name: "",
          auto_state: "saved", auto_error: "", auto_fingerprint: P1,
        },
      })],
    });
    mountPipeline();
    await act(async () => {
      runtimeRef.current?.setSaveTargetDetails("sv1", "合颂", "男");
    });
    // 管线稳定后仍无保存调用：改名不动旧产物（陷阱修复面）
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(saves()).toEqual([]);
    expect((saveNodeOf().metadata as { auto_name?: string }).auto_name).toBe("男");
  });

  it("产物换批（重新抽取）：按当前基名保存，成功后清名落新指纹", async () => {
    // 上一批产物已保存（指纹 P1）：改名不动旧产物，重抽后新产物用名
    useCanvasStore.setState({
      nodes: [makeExtractNode(P1), makeSaveNode({
        metadata: {
          kind: "save_audio", status: "", error: "", target: "", saved_path: "",
          auto_target: "library", auto_dir: "", auto_group: "合颂", auto_name: "",
          auto_state: "saved", auto_error: "", auto_fingerprint: P1,
        },
      })],
    });
    mountPipeline();
    await act(async () => {
      runtimeRef.current?.setSaveTargetDetails("sv1", "合颂", "男");
    });
    await act(async () => {
      useCanvasStore.setState({
        nodes: [makeExtractNode(P2), saveNodeOf()],
      });
    });
    await waitFor(() => {
      expect(saves()).toHaveLength(1);
    });
    expect(saves()[0]).toMatchObject({ sourcePath: P2, groupPath: "合颂", baseName: "男" });
    await waitFor(() => {
      const meta = saveNodeOf().metadata as { auto_state?: string; auto_name?: string; auto_fingerprint?: string };
      expect(meta.auto_state).toBe("saved");
      expect(meta.auto_name).toBe("");
      expect(meta.auto_fingerprint).toBe(P2);
    });
    // 管线稳定后不再追加保存
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(saves()).toHaveLength(1);
  });

  it("先设名后出产物（name-first）：产物一到达即按名落库", async () => {
    useCanvasStore.setState({
      nodes: [makeExtractNode(""), makeSaveNode()],
      connections: [makeConn()],
    });
    mountPipeline();
    await act(async () => {
      runtimeRef.current?.setSaveTargetDetails("sv1", "合颂", "男");
    });
    await new Promise((resolve) => setTimeout(resolve, 20));
    // 上游暂无产物：设名不产生保存
    expect(saves()).toEqual([]);
    await act(async () => {
      useCanvasStore.setState({
        nodes: [makeExtractNode(P2), saveNodeOf()],
      });
    });
    await waitFor(() => {
      expect(saves()).toHaveLength(1);
    });
    expect(saves()[0]).toMatchObject({ sourcePath: P2, baseName: "男" });
  });

  it("存量 JSON 指纹（路径部分一致）：升级首刷不冗余重存", async () => {
    useCanvasStore.setState({
      nodes: [makeExtractNode(P1), makeSaveNode({
        metadata: {
          kind: "save_audio", status: "", error: "", target: "", saved_path: "",
          auto_target: "library", auto_dir: "", auto_group: "合颂", auto_name: "",
          auto_state: "saved", auto_error: "", auto_fingerprint: JSON.stringify([[P1], "合颂", ""]),
        },
      })],
    });
    mountPipeline();
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(saves()).toEqual([]);
  });
});
