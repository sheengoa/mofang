// AI 文本面板的流式逻辑（2026-12-04）：ai_text_generate 阻塞调用 +
// ai-text-chunk 事件逐块回传。设计要点：
// - 监听器 hook 挂载即绑（面板入口常驻挂载、open 控制渲染），多实例
//   面板共存时按 requestId 过滤——只有发起者收增量；
// - 终态以命令返回值为准（事件块序/丢失不至于少字），事件只做打字机；
// - 取消复用生图的 ai_cancel_generation（requestId 由前端生成传入）；
// - 渠道/模型偏好按入口记忆（settings ai_text_pref:<key>），打开时回填。
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

const PREF_PREFIX = "ai_text_pref:";

export interface AiTextPref {
  channelId: string;
  model: string;
}

/** 指令 + 原文的投喂格式：原文用显式分隔包裹，避免与指令混淆。 */
export function buildPrompt(instruction: string, sourceText: string): string {
  return `${instruction}\n\n【原文】\n${sourceText}`;
}

export async function loadAiTextPref(prefKey: string): Promise<AiTextPref> {
  try {
    const raw = await invoke<string>("get_setting", { key: PREF_PREFIX + prefKey });
    if (!raw) return { channelId: "", model: "" };
    const parsed = JSON.parse(raw) as Partial<AiTextPref>;
    return {
      channelId: typeof parsed.channelId === "string" ? parsed.channelId : "",
      model: typeof parsed.model === "string" ? parsed.model : "",
    };
  } catch (e) {
    console.error("Failed to load AI text pref:", e);
    return { channelId: "", model: "" };
  }
}

export async function saveAiTextPref(prefKey: string, pref: AiTextPref): Promise<void> {
  try {
    await invoke("set_setting", { key: PREF_PREFIX + prefKey, value: JSON.stringify(pref) });
  } catch (e) {
    console.error("Failed to save AI text pref:", e);
  }
}

/** 前端生成请求 id（事件关联与取消键）：uuid 不可用时退化随机串。 */
export function genRequestId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) {
    return crypto.randomUUID();
  }
  return `t-${Date.now()}-${Math.random().toString(36).slice(2)}`;
}

interface AiTextRunArgs {
  system: string;
  instruction: string;
  sourceText: string;
  channelId: string;
  model: string;
}

interface AiTextResult {
  text: string;
  error: string;
  cancelled: boolean;
  channel: string;
}

/** 单请求流式状态机：面板同一时刻只允许一个生成（二次点击忽略）。 */
export function useAiTextStream() {
  const [running, setRunning] = useState(false);
  const [output, setOutput] = useState("");
  const [error, setError] = useState("");
  /** 已出字后失败：半文保留与错误提示并存（Rust 侧 failover 只在首
   *  增量前换渠道，出字后的失败原样上抛）。 */
  const [partial, setPartial] = useState(false);
  const requestIdRef = useRef("");

  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listen<{ requestId: string; delta: string }>("ai-text-chunk", (event) => {
      if (event.payload.requestId !== requestIdRef.current) return;
      setOutput((prev) => prev + event.payload.delta);
    }).then((u) => {
      if (disposed) u();
      else unlisten = u;
    });
    return () => {
      disposed = true;
      void unlisten?.();
    };
  }, []);

  const run = useCallback(async (args: AiTextRunArgs) => {
    if (requestIdRef.current) return;
    const requestId = genRequestId();
    requestIdRef.current = requestId;
    setRunning(true);
    setOutput("");
    setError("");
    setPartial(false);
    try {
      const res = await invoke<AiTextResult>("ai_text_generate", {
        requestId,
        prompt: buildPrompt(args.instruction, args.sourceText),
        system: args.system.trim() || null,
        channelId: args.channelId.trim() || null,
        model: args.model.trim() || null,
      });
      setOutput(res.text);
      setError(res.error);
      setPartial(res.error !== "" && res.text !== "" && !res.cancelled);
    } catch (e) {
      setError(typeof e === "string" ? e : String(e));
    } finally {
      requestIdRef.current = "";
      setRunning(false);
    }
  }, []);

  const cancel = useCallback(() => {
    if (!requestIdRef.current) return;
    // 取消命令失败时生成仍在跑：error 行原样提示一次（生成终态返回后
    // 自然覆盖），不能静默吞掉——用户会误以为已停止。
    void invoke("ai_cancel_generation", { requestId: requestIdRef.current }).catch((e) => {
      setError(typeof e === "string" ? e : String(e));
    });
  }, []);

  const reset = useCallback(() => {
    requestIdRef.current = "";
    setRunning(false);
    setOutput("");
    setError("");
    setPartial(false);
  }, []);

  return { running, output, error, partial, run, cancel, reset };
}
