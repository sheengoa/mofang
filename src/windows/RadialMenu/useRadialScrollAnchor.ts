// 径向菜单列表滚动锚点：WebKitGTK 无 scroll anchoring，后台整窗替换
// records 时（粘贴使用重排/资源增删/打开菜单刷新）停留位置会被顶走。
// 随滚动持续记住「视口顶条目 + 偏移」，同视图内容更新后重新对位；
// 视图本身切换（tab/分类/分组/搜索词）则归零从头、旧锚点立即作废，并
// 冻结锚点捕获直到该视图的新内容落地。自 index.tsx 拆出（2026-11-14，
// 架构守卫规则 27 行数上限）。

import { useEffect, useLayoutEffect, useRef } from "react";
import { applyListScrollAnchor, captureListScrollAnchor, type ListScrollAnchor } from "../../utils/scrollAnchor";

export function useRadialScrollAnchor(
  listRef: { current: HTMLDivElement | null },
  listViewKey: string,
  items: unknown[],
  contentIds: unknown[],
) {
  const scrollAnchorRef = useRef<ListScrollAnchor | null>(null);
  // 换视图等待期：非 null 表示已切到该视图键但对应内容尚未落地（后台
  // 加载在途或本地过滤派生中），期间禁止捕获锚点。
  const pendingViewRef = useRef<string | null>(null);
  const lastItemIdsRef = useRef<string>("");
  const lastContentIdsRef = useRef<unknown[]>([]);

  // items/contentIds 每次变化（后台重载/重排/载入完成）后重对位，再按
  // 新位置刷新锚点。useLayoutEffect 在绘制前完成，用户看不到跳动帧。
  useLayoutEffect(() => {
    const list = listRef.current;
    if (!list) return;
    // 内容指纹：条目 id 序列 + 内容源数组身份。换视图的过渡渲染会以旧
    // 内容派生出新 items 数组（useMemo 依赖视图键），数组身份不可信，
    // 必须比对 id 序列；records/phrases 身份则补住「新内容 id 序列恰好
    // 等于旧序列」的重载（内容源被后台整窗替换必换新数组）。
    const itemIds = items
      .map((item) => String((item as { id?: unknown })?.id ?? ""))
      .join("|");
    const itemIdsChanged = itemIds !== lastItemIdsRef.current;
    lastItemIdsRef.current = itemIds;
    const contentChanged =
      lastContentIdsRef.current.length !== contentIds.length ||
      contentIds.some((id, i) => id !== lastContentIdsRef.current[i]);
    lastContentIdsRef.current = contentIds;
    const previous = scrollAnchorRef.current;

    // 换视图：归零从头。滚动容器是同一个 DOM 节点，不主动归零时旧像素
    // 位置会原样带进新视图（分组切「全部」停在上次深度）。等待期捕获
    // 也必须冻结——程序归零本身与用户滚动都会触发 scroll 事件，旧内容
    // 顶条目若被登记到新视图键名下，新列表到达后（分组条目 ⊆ 全部）
    // 对位会把用户带去旧停留条目而非顶部。等待期再次换视图则改挂新键
    // 继续等。新内容以 id 序列或内容源身份变化判定落地。
    if ((previous && previous.viewKey !== listViewKey) || pendingViewRef.current !== null) {
      const settled =
        pendingViewRef.current === listViewKey && (itemIdsChanged || contentChanged);
      pendingViewRef.current = settled ? null : listViewKey;
      list.scrollTop = 0;
      // 换视图即作废旧锚点（含等待期内切回原视图的场景）：旧锚点条目常
      // 仍存在于新视图（分组 ⊂ 全部），不废弃的话 settle 落位或切回原
      // 视图时键恰好匹配，对位会把用户带回切换前的停留位置而非顶部。
      scrollAnchorRef.current = null;
      if (!settled) return;
      // settled：旧锚点已作废，本轮从顶重新捕获，不走下方对位。
    } else if (previous) {
      applyListScrollAnchor(list, previous, listViewKey);
    }
    const captured = captureListScrollAnchor(list, listViewKey);
    // 空态（无条目）不覆盖旧锚点：列表短暂清空又填充（如打开菜单的
    // 重载序列）时，旧锚点仍能把位置找回来。换视图分支锚点已作废
    // （previous?.viewKey !== listViewKey 恒真），空态也照常作废不回填。
    if (captured && (captured.itemId !== null || previous?.viewKey !== listViewKey)) {
      scrollAnchorRef.current = captured;
    }
  }, [items, listRef, listViewKey, contentIds]);

  // 用户滚动期间持续刷新锚点，保证下一次内容替换用的是最新停留位置。
  // 换视图等待期冻结：此刻显示的还是旧内容，捕获会把旧条目登记到新键下。
  useEffect(() => {
    const list = listRef.current;
    if (!list) return;
    const onScroll = () => {
      if (pendingViewRef.current !== null) return;
      const captured = captureListScrollAnchor(list, listViewKey);
      if (captured && captured.itemId !== null) {
        scrollAnchorRef.current = captured;
      }
    };
    list.addEventListener("scroll", onScroll, { passive: true });
    return () => list.removeEventListener("scroll", onScroll);
  }, [listRef, listViewKey]);

  return { scrollAnchorRef };
}
