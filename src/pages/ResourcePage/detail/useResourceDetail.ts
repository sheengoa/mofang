// 资源详情子系统：详情记录状态、打开/关闭（含 history pushState 与
// popstate 回退联动）、滚动位置记忆恢复、Esc 关闭与单条删除确认。
// 自 ResourcePage/index.tsx 拆出（2026-11-14，架构守卫规则 27 行数上限）。
// 记录列表（records）、删除通道、确认框、反馈与缺失计数、列表滚动
// 容器经 params 注入。
//
// 滚动恢复双轨（守卫：规则 21）：详情往返列表整体重挂载，卡片
// content-visibility: auto 的占位高度（contain-intrinsic-size）先于
// 真实内容参与布局，按像素直接恢复会落在错位内容上；因此像素兜底
// （pendingScrollTopRef，锚点条目已删除时唯一退路）之外，再按「视口
// 顶条目 + 偏移」条目级对位（utils/scrollAnchor.ts），条目元素在
// 占位布局下也能定位，回摆不依赖真实卡片高度。视图键（分组/筛选/
// 搜索/排序）在详情期间变化则锚点作废，仅像素兜底。

import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { RefObject } from "react";
import type { ClipboardRecord } from "../../../types";
import type { RecordView } from "../../../domain/recordView";
import type { DeleteRecordsSummary } from "../../../stores/clipboardStore";
import { useEscapeKey } from "../../../hooks/useEscapeKey";
import { useGlobalSearchStore } from "../../../stores/globalSearchStore";
import {
  applyListScrollAnchorUntilSettled,
  captureListScrollAnchor,
  type ListScrollAnchor,
} from "../../../utils/scrollAnchor";

/** 资源列表条目的滚动锚点属性：挂在 .resource-item 上（ResourcePage
 * 渲染），详情往返用它把视口顶条目摆回原位。 */
export const RESOURCE_SCROLL_ITEM_ATTRIBUTE = "data-resource-item-id";

export function useResourceDetail({
  records,
  deleteRecord,
  setConfirmState,
  showFeedback,
  setMissingCount,
  resourceListRef,
  scrollViewKey,
}: {
  records: ClipboardRecord[];
  deleteRecord: (id: string) => Promise<DeleteRecordsSummary>;
  setConfirmState: (state: {
    message: string;
    hint?: string;
    onConfirm: () => void | Promise<void>;
  } | null) => void;
  showFeedback: (next: "deleteFailed" | "deletedWithMissing" | "openFailed") => void;
  setMissingCount: (count: number) => void;
  resourceListRef: RefObject<HTMLDivElement | null>;
  /** 详情往返滚动锚点的视图键：分组/筛选/搜索/排序拼串，变化即锚点作废。 */
  scrollViewKey: string;
}) {
  const { t } = useTranslation();
  const [detailRecordId, setDetailRecordId] = useState<string | null>(null);
  const [detailRecord, setDetailRecord] = useState<ClipboardRecord | null>(null);
  const detailHistoryRef = useRef(false);
  const pendingScrollTopRef = useRef<number | null>(null);
  const scrollAnchorRef = useRef<ListScrollAnchor | null>(null);

  const closeDetail = useCallback(() => {
    if (!detailRecordId) return;
    if (detailHistoryRef.current) {
      window.history.back();
      return;
    }
    setDetailRecord(null);
    setDetailRecordId(null);
  }, [detailRecordId]);

  const handleDeleteRecord = useCallback((id: string) => {
    setConfirmState({
      message: t("resources.confirmDelete"),
      hint: t("resources.confirmDeleteHint"),
      onConfirm: async () => {
        try {
          const summary = await deleteRecord(id);
          if (detailRecordId === id) closeDetail();
          if (summary && summary.filesAlreadyMissing > 0) {
            setMissingCount(summary.filesAlreadyMissing);
            showFeedback("deletedWithMissing");
          }
        } catch {
          showFeedback("deleteFailed");
        }
      },
    });
  }, [closeDetail, deleteRecord, detailRecordId, setConfirmState, setMissingCount, showFeedback, t]);

  const openDetailRecord = useCallback((record: ClipboardRecord) => {
    const list = resourceListRef.current;
    pendingScrollTopRef.current = list?.scrollTop ?? 0;
    scrollAnchorRef.current = list
      ? captureListScrollAnchor(list, scrollViewKey, RESOURCE_SCROLL_ITEM_ATTRIBUTE)
      : null;
    setDetailRecord(record);
    detailHistoryRef.current = true;
    setDetailRecordId(record.id);
    window.history.pushState({ resourceDetailId: record.id }, "", `#resource/${record.id}`);
  }, [resourceListRef, scrollViewKey]);

  const openDetail = useCallback((view: RecordView) => {
    const record = records.find((r) => r.id === view.id);
    if (!record) return;
    openDetailRecord(record);
  }, [openDetailRecord, records]);

  // 浏览器返回键（popstate）时关闭详情：openDetail pushState 的对向操作。
  useEffect(() => {
    const handlePopState = () => {
      if (!detailRecordId) return;
      detailHistoryRef.current = false;
      setDetailRecord(null);
      setDetailRecordId(null);
    };
    window.addEventListener("popstate", handlePopState);
    return () => window.removeEventListener("popstate", handlePopState);
  }, [detailRecordId]);

  // 关闭详情后恢复进入前的列表滚动位置，两阶段：第一帧像素落位把视口
  // 摆进深滚区（锚点条目可能已被删除的兜底）；随后交由收敛式对位逐帧
  // 把锚点钉回捕获偏移——content-visibility 的渲染化是渐进多帧结算的
  // （列表重挂载清零 auto 高度记忆，sh 在若干帧里持续增长），单次对位
  // 落在中间几何上必偏，收敛循环让锚点在结算期间始终不漂（机制详见
  // utils/scrollAnchor.ts 的 applyListScrollAnchorUntilSettled 注释）。
  useEffect(() => {
    if (detailRecordId || pendingScrollTopRef.current === null) return;
    const top = pendingScrollTopRef.current;
    pendingScrollTopRef.current = null;
    const anchor = scrollAnchorRef.current;
    scrollAnchorRef.current = null;
    let stopSettle = () => {};
    const frame = requestAnimationFrame(() => {
      const list = resourceListRef.current;
      if (!list) return;
      list.scrollTo({ top, behavior: "auto" });
      stopSettle = applyListScrollAnchorUntilSettled(
        list,
        anchor,
        scrollViewKey,
        RESOURCE_SCROLL_ITEM_ATTRIBUTE,
      );
    });
    return () => {
      cancelAnimationFrame(frame);
      stopSettle();
    };
  }, [detailRecordId, resourceListRef, scrollViewKey]);

  // 详情页 Esc 关闭：输入控件内不拦（先让输入框自己响应）。
  useEscapeKey((event) => {
    const target = event.target as HTMLElement | null;
    if (target && (target.tagName === "TEXTAREA" || target.tagName === "INPUT")) return;
    event.preventDefault();
    closeDetail();
  }, Boolean(detailRecordId));

  // 全局搜索（Ctrl+K）结果直开：消费本页 panel 的 pendingOpen 交接。
  // 页内 find 优先（详情内容随刷新保持新鲜），miss 用交接记录兜底——
  // 搜索结果不一定在当前分组/筛选视图里（stores/globalSearchStore）。
  const pendingOpen = useGlobalSearchStore((s) => s.pendingOpen);
  useEffect(() => {
    const handoff = pendingOpen?.record;
    if (!pendingOpen || pendingOpen.panel !== "resources" || !handoff) return;
    openDetailRecord(records.find((r) => r.id === handoff.id) ?? handoff);
    useGlobalSearchStore.getState().consumePendingOpen();
  }, [pendingOpen, openDetailRecord, records]);

  return {
    detailRecord,
    setDetailRecord,
    detailRecordId,
    closeDetail,
    openDetail,
    openDetailRecord,
    handleDeleteRecord,
  };
}
