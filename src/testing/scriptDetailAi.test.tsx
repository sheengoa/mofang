// @vitest-environment jsdom
// 剧本详情窗 AI 入口全链路（2026-12-04 审查补验证）：已挂接剧本 →
// 「AI 剧本」按钮开面板 → 续写预设生成 → 「插入」经
// write_resource_text_content 追加写回文件。画布双击手势在浏览器
// mock 自动化里难以稳定触发（既有局限），此处以确定性单测钉住
// 详情窗侧的按钮 → 面板 → 写回接线（按钮渲染本体另在
// detailWindow.test.tsx 的剧本详情体用例覆盖）。
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "../i18n";
import { ProjectDetailWindow, type DetailWindowOps } from "../pages/ResourcePage/projectView/canvas/DetailWindow";

const { invokeMock, listenMock } = vi.hoisted(() => ({ invokeMock: vi.fn(), listenMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: listenMock }));
listenMock.mockResolvedValue(() => undefined);

function makeOps(overrides: Partial<DetailWindowOps> = {}): DetailWindowOps {
  return {
    libraryRoot: "",
    overview: null,
    segments: [],
    nodeLinks: [],
    pendingLinks: [],
    characters: [],
    locations: [],
    props: [],
    prompts: [],
    promptPhs: [],
    scriptPhs: [],
    setVoice: vi.fn(),
    setAvatar: vi.fn(),
    setReferences: vi.fn(),
    setImageBindings: vi.fn(),
    saveProfile: vi.fn(),
    openDetail: vi.fn(),
    loadEntity: vi.fn(),
    removeLink: vi.fn(),
    attachEntities: vi.fn(),
    openOutputPick: vi.fn(),
    openPromptPick: vi.fn(),
    openScriptPick: vi.fn(),
    nodeFaces: {},
    addNodeFace: vi.fn(),
    removeNodeFace: vi.fn(),
    backTarget: null,
    goBack: vi.fn(),
    onClose: vi.fn(),
    ...overrides,
  } as DetailWindowOps;
}

beforeEach(() => {
  invokeMock.mockReset();
});

afterEach(() => {
  cleanup();
});

describe("剧本详情窗 AI 入口（2026-12-04）", () => {
  it("未挂接剧本时不显示 AI 按钮；已挂接显示且能开面板写回", async () => {
    // 空剧本：foot 只有挂接入口，无 AI 按钮
    const { rerender } = render(
      <ProjectDetailWindow
        target={{ kind: "scriptPh", key: "script:sp-1" }}
        ops={makeOps({ scriptPhs: [{ id: "sp-1", path: "" }] })}
      />,
    );
    expect(screen.getByText("挂接剧本")).toBeTruthy();
    expect(screen.queryByText("AI 润色 / 续写")).toBeNull();

    // 已挂接：预览加载后 AI 按钮出现（面板源文 = 预览内容）
    invokeMock.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === "read_resource_text_preview") {
        return { content: "第一场：雨夜。", truncated: false };
      }
      if (cmd === "ai_text_generate") {
        return { text: "续写的新内容", error: "", cancelled: false, channel: "c1" };
      }
      if (cmd === "write_resource_text_content") {
        return { content: String(args.content), record_type: "file" };
      }
      if (cmd === "get_setting") return "";
      return null;
    });
    rerender(
      <ProjectDetailWindow
        target={{ kind: "scriptPh", key: "script:sp-1" }}
        ops={makeOps({ scriptPhs: [{ id: "sp-1", path: "scripts/第一集剧本.txt" }] })}
      />,
    );
    const aiBtn = await screen.findByText("AI 润色 / 续写");
    fireEvent.click(aiBtn);

    // 面板打开（标题「AI 剧本」，portal 到 body）
    expect(await screen.findByText("AI 剧本")).toBeTruthy();
    // 续写预设 → 生成（mock 终值直达）→ 动作行恢复
    fireEvent.click(screen.getByText("续写"));
    const replaceBtn = await screen.findByText("替换原文");
    expect(replaceBtn).toBeTruthy();
    // 「插入」= 追加文末写回
    fireEvent.click(screen.getByText("插入"));
    await waitFor(() => {
      const write = invokeMock.mock.calls.find(([cmd]) => cmd === "write_resource_text_content");
      expect(write).toBeTruthy();
      expect((write as unknown[])[1]).toMatchObject({
        path: "scripts/第一集剧本.txt",
        content: "第一场：雨夜。\n续写的新内容",
        id: null,
      });
    });
    // 应用后面板关闭
    expect(screen.queryByText("AI 剧本")).toBeNull();
  });

  it("预设一键走 ai_text_generate，system/prompt 组装含原文", async () => {
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "read_resource_text_preview") {
        return { content: "第一场：雨夜。", truncated: false };
      }
      if (cmd === "ai_text_generate") {
        return { text: "润色后的全文", error: "", cancelled: false, channel: "c1" };
      }
      if (cmd === "get_setting") return "";
      return null;
    });
    render(
      <ProjectDetailWindow
        target={{ kind: "scriptPh", key: "script:sp-1" }}
        ops={makeOps({ scriptPhs: [{ id: "sp-1", path: "scripts/第一集剧本.txt" }] })}
      />,
    );
    fireEvent.click(await screen.findByText("AI 润色 / 续写"));
    fireEvent.click(await screen.findByText("润色"));
    await screen.findByText("替换原文");
    const gen = invokeMock.mock.calls.find(([cmd]) => cmd === "ai_text_generate");
    expect(gen).toBeTruthy();
    const payload = (gen as unknown[])[1] as { system: string; prompt: string };
    expect(payload.system).toContain("短剧编剧");
    expect(payload.prompt).toContain("【原文】");
    expect(payload.prompt).toContain("第一场：雨夜。");
  });
});
