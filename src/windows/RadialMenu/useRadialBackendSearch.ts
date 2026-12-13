// 径向菜单搜索会话：剪藏/资源 tab 的搜索词透传后端 + Enter 粘贴首条命中。
// 自 index.tsx 拆出（架构守卫规则 27 行数上限）。

// 剪藏/资源 tab 的搜索词走 list_clipboard_records 的 search 参数，与主
// 窗口资源页同链路（正文/路径/备注/文件正文——文件承载文本资源的正文
// 只有后端能读，本地预览对它不可见）。300ms 防抖与主窗口同档；竞态由
// store 加载代数守卫（setSearch/loadRecords 各自自增代数，最后者赢）。
// 快捷输入短语全量在本地（list_phrases 返回全文），不走后端链路。
// 挂载首跑跳过（show 处理器已按无过滤加载）；收起后的清词（resetState
// 置 visibleRef=false）不再触发后端查询，下次呼出自然恢复全量。

import { useEffect, useRef } from "react";
import { useClipboardStore } from "../../stores/clipboardStore";
import { shouldUseTerminalPasteForMouseTrigger, type PasteMode } from "../../utils/pasteMode";
import type { RadialItem } from "./radialShared";

export function useRadialBackendSearch({
  activeTab,
  searchQuery,
  resourceGroupRef,
  visibleRef,
  items,
  handleItemPaste,
  pasteLeftClick,
}: {
  activeTab: string;
  searchQuery: string;
  resourceGroupRef: { current: string | null };
  visibleRef: { current: boolean };
  items: RadialItem[];
  handleItemPaste: (itemIds: string | string[], terminal?: boolean) => void;
  pasteLeftClick: PasteMode;
}) {
  const primedRef = useRef(false);
  useEffect(() => {
    if (!primedRef.current) {
      primedRef.current = true;
      return;
    }
    if (!visibleRef.current) return;
    const query = searchQuery.trim();
    if (activeTab === "phrases") return;
    // 防抖窗口内继续输入只保留最后一击；词与 tab 任一变化都重新计时。
    const timer = window.setTimeout(() => {
      const store = useClipboardStore.getState();
      store.setSearch(query);
      if (activeTab === "resources") {
        store.loadRecords(false, "resources", resourceGroupRef.current);
      } else {
        store.loadRecords(false, "all");
      }
    }, 300);
    return () => window.clearTimeout(timer);
  }, [activeTab, searchQuery, resourceGroupRef, visibleRef]);

  // Enter 粘贴首条「命中」；空词不动作——防自动聚焦下误按意外粘贴首条。
  // 剪藏/资源 tab 的过滤已异步化（300ms 防抖 + 后端查询在途）：结果集
  // 尚未跟上输入时 items 还是上一轮列表，直接粘贴首条会贴错内容——
  // 过滤词未落 store 或加载在途时忽略本次 Enter，结果到位后再按生效；
  // 快捷输入短语本地过滤同步完成，不受此门影响。
  const handleSearchEnter = () => {
    const query = searchQuery.trim();
    if (!query || items.length === 0) return;
    if (activeTab !== "phrases") {
      const store = useClipboardStore.getState();
      if (store.search !== query || store.loading) return;
    }
    handleItemPaste(items[0].id, shouldUseTerminalPasteForMouseTrigger(pasteLeftClick, "left"));
  };
  return { handleSearchEnter };
}
