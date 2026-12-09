// @vitest-environment jsdom
// useAiTextStream 状态机回归（2026-12-04 文本 AI）：事件按 requestId 过滤
// （多实例面板只有发起者收增量）、终态以命令返回值为准（事件丢块不至于
// 少字）、取消走 ai_cancel_generation、半文保留 partial 语义、偏好记忆
// 读写与 prompt 组装。
import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { buildPrompt, genRequestId, loadAiTextPref, saveAiTextPref, useAiTextStream } from "./useAiTextStream";

const { invokeMock, listenMock } = vi.hoisted(() => ({ invokeMock: vi.fn(), listenMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: listenMock }));

/** 捕获 ai-text-chunk 处理器：用例直接投喂事件模拟后端逐块回传。 */
let chunkHandler: ((event: { payload: { requestId: string; delta: string } }) => void) | null = null;

beforeEach(() => {
  invokeMock.mockReset();
  listenMock.mockReset();
  chunkHandler = null;
  listenMock.mockImplementation((_event: string, handler: (event: { payload: { requestId: string; delta: string } }) => void) => {
    chunkHandler = handler;
    return Promise.resolve(() => undefined);
  });
});

describe("buildPrompt / genRequestId", () => {
  it("prompt 组装带显式原文分隔", () => {
    expect(buildPrompt("扩写它", "一只猫")).toBe("扩写它\n\n【原文】\n一只猫");
  });

  it("requestId 每次不同", () => {
    expect(genRequestId()).not.toBe(genRequestId());
  });
});

/** 受控 promise：让 invoke 挂起，测试中途投喂终值（取消/半文时序用）。 */
function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

describe("useAiTextStream", () => {
  it("run 组装参数、事件增量上屏、终态以命令返回为准", async () => {
    invokeMock.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === "ai_text_generate") {
        // 事件先行回传两块（含一块乱序方不匹配），命令终值才是权威全文。
        chunkHandler?.({ payload: { requestId: String(args.requestId), delta: "你好" } });
        chunkHandler?.({ payload: { requestId: "other-run", delta: "旁听" } });
        return { text: "你好，墨坊", error: "", cancelled: false, channel: "ch-1" };
      }
      return null;
    });
    const { result } = renderHook(() => useAiTextStream());
    await act(async () => {
      await result.current.run({ system: "设定", instruction: "扩写", sourceText: "原文", channelId: "ch-1", model: "" });
    });
    expect(invokeMock).toHaveBeenCalledWith("ai_text_generate", {
      requestId: expect.any(String),
      prompt: "扩写\n\n【原文】\n原文",
      system: "设定",
      channelId: "ch-1",
      // 空模型转 null（走渠道/全局默认解析链）
      model: null,
    });
    expect(result.current.output).toBe("你好，墨坊");
    expect(result.current.running).toBe(false);
    expect(result.current.error).toBe("");
    expect(result.current.partial).toBe(false);
  });

  it("未匹配 requestId 的增量不上屏（多实例面板互不串台）", async () => {
    let resolveRun: (value: unknown) => void = () => undefined;
    invokeMock.mockImplementation(() => new Promise((resolve) => { resolveRun = resolve; }));
    const { result } = renderHook(() => useAiTextStream());
    let runPromise: Promise<void> = Promise.resolve();
    act(() => {
      runPromise = result.current.run({ system: "", instruction: "i", sourceText: "s", channelId: "", model: "" });
    });
    await waitFor(() => expect(result.current.running).toBe(true));
    act(() => {
      // 别的发起（旧窗口/另一入口）的增量：requestId 不匹配，必须丢弃
      chunkHandler?.({ payload: { requestId: "stale-run", delta: "串台" } });
    });
    expect(result.current.output).toBe("");
    await act(async () => {
      resolveRun({ text: "终值", error: "", cancelled: false, channel: "" });
      await runPromise;
    });
    expect(result.current.output).toBe("终值");
  });

  it("运行中事件增量实时累加（打字机）", async () => {
    let resolveRun: (value: unknown) => void = () => undefined;
    invokeMock.mockImplementation(() => new Promise((resolve) => { resolveRun = resolve; }));
    const { result } = renderHook(() => useAiTextStream());
    let runPromise: Promise<void> = Promise.resolve();
    act(() => {
      runPromise = result.current.run({ system: "", instruction: "i", sourceText: "s", channelId: "", model: "" });
    });
    // run 已把 requestIdRef 置为本次 id：从 invoke 参数里回读。
    const invokeArgs = invokeMock.mock.calls.at(-1)?.[1] as { requestId: string };
    await waitFor(() => expect(result.current.running).toBe(true));
    act(() => {
      chunkHandler?.({ payload: { requestId: invokeArgs.requestId, delta: "流" } });
      chunkHandler?.({ payload: { requestId: invokeArgs.requestId, delta: "式" } });
    });
    expect(result.current.output).toBe("流式");
    await act(async () => {
      resolveRun({ text: "流式输出", error: "", cancelled: false, channel: "" });
      await runPromise;
    });
    expect(result.current.output).toBe("流式输出");
  });

  it("取消调用 ai_cancel_generation 且 cancelled 终态不算 partial", async () => {
    const d = deferred<{ text: string; error: string; cancelled: boolean; channel: string }>();
    invokeMock.mockImplementation(async (cmd: string) => {
      if (cmd === "ai_cancel_generation") return null;
      return d.promise;
    });
    const { result } = renderHook(() => useAiTextStream());
    let runPromise: Promise<void> = Promise.resolve();
    act(() => {
      runPromise = result.current.run({ system: "", instruction: "i", sourceText: "s", channelId: "", model: "" });
    });
    await waitFor(() => expect(result.current.running).toBe(true));
    act(() => {
      result.current.cancel();
    });
    expect(invokeMock).toHaveBeenCalledWith("ai_cancel_generation", { requestId: expect.any(String) });
    d.resolve({ text: "前半", error: "已取消", cancelled: true, channel: "ch-1" });
    await act(async () => {
      await runPromise;
    });
    expect(result.current.running).toBe(false);
    expect(result.current.output).toBe("前半");
    expect(result.current.partial).toBe(false);
  });

  it("取消命令失败：error 行原地提示一次（终态返回后覆盖），不逃逸未处理拒绝", async () => {
    let resolveRun: (value: unknown) => void = () => undefined;
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "ai_cancel_generation") return Promise.reject("cancel invoke failed");
      return new Promise((resolve) => { resolveRun = resolve; });
    });
    const { result } = renderHook(() => useAiTextStream());
    let runPromise: Promise<void> = Promise.resolve();
    act(() => {
      runPromise = result.current.run({ system: "", instruction: "i", sourceText: "s", channelId: "", model: "" });
    });
    await waitFor(() => expect(result.current.running).toBe(true));
    await act(async () => {
      result.current.cancel();
    });
    // 取消失败不能静默（用户会误以为已停止）：面板 error 行提示一次。
    await waitFor(() => expect(result.current.error).toContain("cancel invoke failed"));
    await act(async () => {
      resolveRun({ text: "终值", error: "", cancelled: false, channel: "" });
      await runPromise;
    });
    // 生成终态返回后覆盖临时提示。
    expect(result.current.error).toBe("");
  });

  it("半文失败：partial 置位、错误与文本并存", async () => {
    invokeMock.mockResolvedValue({ text: "半", error: "渠道「A」：HTTP 500（已生成部分文本，因出错中止）", cancelled: false, channel: "A" });
    const { result } = renderHook(() => useAiTextStream());
    await act(async () => {
      await result.current.run({ system: "", instruction: "i", sourceText: "s", channelId: "", model: "" });
    });
    expect(result.current.partial).toBe(true);
    expect(result.current.output).toBe("半");
    expect(result.current.error).toContain("HTTP 500");
  });

  it("命令抛错（字符串）进 error，running 复位", async () => {
    invokeMock.mockRejectedValue("没有可用的文本渠道：请到 设置 → 画布 为渠道填写文本模型");
    const { result } = renderHook(() => useAiTextStream());
    await act(async () => {
      await result.current.run({ system: "", instruction: "i", sourceText: "s", channelId: "", model: "" });
    });
    expect(result.current.running).toBe(false);
    expect(result.current.error).toContain("文本模型");
    expect(result.current.output).toBe("");
  });

  it("reset 清空全部状态", async () => {
    invokeMock.mockResolvedValue({ text: "结果", error: "", cancelled: false, channel: "" });
    const { result } = renderHook(() => useAiTextStream());
    await act(async () => {
      await result.current.run({ system: "", instruction: "i", sourceText: "s", channelId: "", model: "" });
    });
    act(() => {
      result.current.reset();
    });
    expect(result.current.output).toBe("");
    expect(result.current.error).toBe("");
    expect(result.current.partial).toBe(false);
  });
});

describe("偏好记忆", () => {
  it("loadAiTextPref 解析 settings 存的 JSON；坏值退空", async () => {
    invokeMock.mockImplementation(async (cmd: string, args: Record<string, unknown>) => {
      if (cmd === "get_setting" && args.key === "ai_text_pref:prompt-node") {
        return JSON.stringify({ channelId: "ch-9", model: "gpt-4o" });
      }
      return "";
    });
    const pref = await loadAiTextPref("prompt-node");
    expect(pref).toEqual({ channelId: "ch-9", model: "gpt-4o" });
    invokeMock.mockResolvedValue("not-json{");
    const bad = await loadAiTextPref("prompt-node");
    expect(bad).toEqual({ channelId: "", model: "" });
  });

  it("saveAiTextPref 落 JSON", async () => {
    invokeMock.mockResolvedValue(null);
    await saveAiTextPref("script-paper", { channelId: "ch-2", model: "m" });
    expect(invokeMock).toHaveBeenCalledWith("set_setting", {
      key: "ai_text_pref:script-paper",
      value: JSON.stringify({ channelId: "ch-2", model: "m" }),
    });
  });
});
