// 资源页标签过滤子系统：标签目录（下拉数据源）、过滤态、选中处理器、
// 批量打标对话框状态与应用后修补 —— 自 ResourcePage/index.tsx 拆出
// （架构守卫规则 27 行数上限）。过滤口径与列表加载共用 store 参数
// （loadRecords 第 4 参），卡片标签点击与下拉共用同一处理器。

import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useResourceStore } from "../../../stores/clipboardStore";
import type { ClipboardRecord } from "../../../types";
import { useResourceTagDirectory } from "./useResourceTagDirectory";

export function useResourceTagFilter({
  setDetailRecord,
}: {
  setDetailRecord: (update: (prev: ClipboardRecord | null) => ClipboardRecord | null) => void;
}) {
  const { t } = useTranslation();
  const resourceTag = useResourceStore((s) => s.resourceTag);
  const setStoreResourceTag = useResourceStore((s) => s.setResourceTag);
  const loadRecords = useResourceStore((s) => s.loadRecords);
  const updateResourceTags = useResourceStore((s) => s.updateResourceTags);
  // 标签目录（过滤下拉数据源，事件驱动刷新）与批量打标对话框状态。
  const { tags: tagDirectory } = useResourceTagDirectory();
  const [tagDialogIds, setTagDialogIds] = useState<string[] | null>(null);

  // 下拉选项 = 「全部」+ 标签目录（带使用计数）。
  const tagFilterOptions = useMemo(() => ([
    { value: "", label: t("resources.tagFilterAll") },
    ...tagDirectory.map((entry) => ({
      value: entry.name,
      label: `${entry.name} (${entry.count})`,
    })),
  ]), [tagDirectory, t]);

  // 选标签（卡片标签点击与下拉共用）：置 store 过滤态并按新口径重载。
  // resourceGroup 传 undefined 保留既有分组浏览态，仅切换标签维度。
  const handleSelectTag = useCallback((tag: string | null) => {
    setStoreResourceTag(tag);
    void loadRecords(false, "resources", undefined, tag);
  }, [setStoreResourceTag, loadRecords]);

  // 批量打标完成：逐条修补列表记录与打开中的详情记录；目录刷新由
  // 对话框广播的 resource-tags-changed 驱动。
  const handleBatchTagsApplied = useCallback((updates: { id: string; tags: string[] }[]) => {
    for (const update of updates) {
      updateResourceTags(update.id, update.tags);
    }
    setDetailRecord((prev) => {
      if (!prev) return prev;
      const matched = updates.find((update) => update.id === prev.id);
      return matched ? { ...prev, tags: matched.tags } : prev;
    });
  }, [updateResourceTags, setDetailRecord]);

  return {
    resourceTag,
    tagFilterOptions,
    handleSelectTag,
    handleBatchTagsApplied,
    tagDialogIds,
    setTagDialogIds,
  };
}
