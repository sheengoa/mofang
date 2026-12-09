// 径向菜单数字键速贴：呼出菜单后按 1-9 直接粘贴当前列表第 N 条（items 即
// 渲染顺序，视觉第 N 条 = items[N-1]），三 tab 通用。粘贴复用
// handleItemPaste 单条路径（收起 → 隐藏 → 归还焦点 → 粘贴），语义等同
// 左键单击（pasteLeftClick 主模式）。自 index.tsx 拆出独立 hook（架构
// 守卫规则 27：components/RadialMenu 上限 1000 行，index 已近顶格）；
// document 级 keydown 自持，不与 index 的 Esc 处理器耦合。

// 与「呼出即聚焦搜索框」（index show 处理器 searchInputRef.focus()，
// 启动器式零点击入口）的共存口径：搜索框为空时数字键归速贴通道而非
// 打字——这正是「呼出 → 按 1」链路成立的前提；代价是空框时无法以数字
// 开头搜索（先输一个非数字字符即可）。搜索词非空、焦点在其它可编辑
// 元素（分组下拉搜索、定时面板字段）或 IME 合成中（数字是选候选）时
// 数字照常输入，不拦截。空框内命中速贴通道即 preventDefault：数字不得
// 落入搜索框（含越界数字——第 N 条不存在时整键吞掉，而非转成搜索词）。

import { useEffect, useRef, type RefObject } from "react";
import { shouldUseTerminalPasteForMouseTrigger, type PasteMode } from "../../utils/pasteMode";
import type { RadialItem } from "./radialShared";

export function useRadialNumberPaste({
  visibleRef,
  searchInputRef,
  searchQuery,
  items,
  handleItemPaste,
  pasteLeftClick,
}: {
  visibleRef: { current: boolean };
  searchInputRef: RefObject<HTMLInputElement | null>;
  searchQuery: string;
  items: RadialItem[];
  handleItemPaste: (itemIds: string | string[], terminal?: boolean) => void;
  pasteLeftClick: PasteMode;
}) {
  // 监听器只装一次，变化值经 ref 读取（同 index 键盘处理器的 visibleRef
  // 口径）；ref 同步走 effect（渲染期禁改 ref，react-hooks/refs）。
  const itemsRef = useRef(items);
  const searchQueryRef = useRef(searchQuery);
  const pasteLeftClickRef = useRef(pasteLeftClick);
  const handleItemPasteRef = useRef(handleItemPaste);
  useEffect(() => { itemsRef.current = items; }, [items]);
  useEffect(() => { searchQueryRef.current = searchQuery; }, [searchQuery]);
  useEffect(() => { pasteLeftClickRef.current = pasteLeftClick; }, [pasteLeftClick]);
  useEffect(() => { handleItemPasteRef.current = handleItemPaste; }, [handleItemPaste]);

  useEffect(() => {
    const handleKeyDown = (e: KeyboardEvent) => {
      if (!visibleRef.current) return;
      // 仅裸数字键 1-9（e.key 同值覆盖小键盘；组合键留给系统与用户）。
      if (e.ctrlKey || e.altKey || e.metaKey || e.shiftKey) return;
      if (e.isComposing) return;
      if (!/^[1-9]$/.test(e.key)) return;
      // 可编辑元素内数字归输入，唯一例外是「空的搜索框」——呼出即聚焦，
      // 空框数字键必须能速贴，零点击链路才成立。
      const target = e.target;
      const editable = target instanceof HTMLElement
        && (target.isContentEditable
          || target instanceof HTMLInputElement
          || target instanceof HTMLTextAreaElement);
      const quickPasteChannel = !editable
        || (target === searchInputRef.current && searchQueryRef.current === "");
      if (!quickPasteChannel) return;
      // 速贴通道吞键：即便越界（第 N 条不存在）也不让数字转成搜索词。
      e.preventDefault();
      const item = itemsRef.current[Number(e.key) - 1];
      if (!item) return;
      handleItemPasteRef.current(
        item.id,
        shouldUseTerminalPasteForMouseTrigger(pasteLeftClickRef.current, "left"),
      );
    };
    document.addEventListener("keydown", handleKeyDown);
    return () => document.removeEventListener("keydown", handleKeyDown);
  }, [searchInputRef, visibleRef]);
}
