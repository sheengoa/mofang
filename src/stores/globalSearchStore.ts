// 全局搜索（Ctrl+K）跨域交接 store：三域结果点击后的「打开详情」交接
// 通道 + 快捷输入全量缓存。overlay 组件（仅主窗口挂载）写入 pendingOpen
// 并切换面板；三个页面各自监听，panel 匹配者消费并直开详情。
//
// 直开兜底：三页详情状态原设计都从「当前列表」按 id 解析（records.find /
// phrases.find），全局搜索结果不一定在目标页当前视图里（分类/分组/搜索
// 过滤），故交接携带记录本体作为解析兜底——页内 find 优先（内容随刷新
// 保持新鲜），miss 时用交接对象（此刻它就是后端最新返回）。
import { create } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { ClipboardRecord, Phrase } from "../types";
import { useSettingsStore } from "./settingsStore";

export type GlobalSearchPanel = "clipboard" | "phrases" | "resources";

export interface GlobalSearchPendingOpen {
  panel: GlobalSearchPanel;
  /** clipboard/resources 域的直开兜底记录。 */
  record?: ClipboardRecord;
  /** phrases 域的直开兜底短语（页面自派生详情 record）。 */
  phrase?: Phrase;
}

interface GlobalSearchState {
  pendingOpen: GlobalSearchPendingOpen | null;
  /** 全量短语缓存：overlay 打开时刷新一次，输入时本地过滤。 */
  phrases: Phrase[] | null;
  requestOpen: (pending: GlobalSearchPendingOpen) => void;
  consumePendingOpen: () => void;
  loadPhrases: () => Promise<void>;
}

/** 快捷输入本地过滤（content+title includes，同 PhrasePage 口径）。
 *  纯函数放 store 文件（react-refresh/only-export-components 禁止与
 *  组件同文件导出非组件）。 */
export function filterPhrases(phrases: Phrase[] | null, query: string): Phrase[] {
  const q = query.trim().toLowerCase();
  if (!phrases || !q) return [];
  return phrases.filter(
    (p) =>
      p.content.toLowerCase().includes(q) ||
      (p.title ?? "").toLowerCase().includes(q),
  );
}

export const useGlobalSearchStore = create<GlobalSearchState>((set) => ({
  pendingOpen: null,
  phrases: null,
  requestOpen: (pending) => set({ pendingOpen: pending }),
  consumePendingOpen: () => set({ pendingOpen: null }),
  // 排序偏好与快捷输入页同源（contentSort），结果顺序与页面口径一致。
  loadPhrases: async () => {
    try {
      const phrases = await invoke<Phrase[]>("list_all_phrases", {
        sortBy: useSettingsStore.getState().contentSort,
      });
      set({ phrases: Array.isArray(phrases) ? phrases : [] });
    } catch (e) {
      console.error("Failed to load all phrases for global search:", e);
    }
  },
}));
