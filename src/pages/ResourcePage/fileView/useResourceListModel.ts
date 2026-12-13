// 资源列表视图模型（自 ResourcePage/index 拆出）：类型/缺失过滤、分组浏览
// 的「最新/最旧」本地排序（「全部」视图按内容排序偏好由后端排序）、记录视
// 图构建与高度感知分列（适配层 resourceColumnPacking）。列数不在此处观察
// ——useCardColumns 观察的是页面滚动容器宽度，由页面持有后注入 columnCount。
import { useMemo } from "react";
import { isResourceRecord } from "../../../domain/records";
import { matchesResourceType } from "../../../domain/mediaKind";
import { buildRecordView, type RecordView } from "../../../domain/recordView";
import { useRecordLocale } from "../../../hooks/useRecordLocale";
import { packResourceColumnsForViews } from "./resourceColumnPacking";
import type { ResourcePageTypeFilter } from "./resourceTypeFilters";
import type { ClipboardRecord } from "../../../types";

export function useResourceListModel(options: {
  records: ClipboardRecord[];
  typeFilter: ResourcePageTypeFilter;
  resourceGroup: string | null;
  sortOrderLocal: "newest" | "oldest";
  columnCount: number;
}) {
  const { records, typeFilter, resourceGroup, sortOrderLocal, columnCount } = options;

  const filteredRecords = useMemo(() => {
    const next = records.filter((record) => (
      isResourceRecord(record)
      && (typeFilter === "missing"
        ? Boolean(record.resource_missing)
        : matchesResourceType(record, typeFilter))
    ));
    // 分组浏览保留「最新/最旧」本地排序；「全部」视图按内容排序偏好由后端排序。
    if (resourceGroup !== null && sortOrderLocal === "oldest") {
      return [...next].sort((left, right) => (
        new Date(left.created_at).getTime() - new Date(right.created_at).getTime()
      ));
    }
    return next;
  }, [records, typeFilter, resourceGroup, sortOrderLocal]);

  const visibleIds = useMemo(
    () => filteredRecords.map((record) => record.id),
    [filteredRecords],
  );

  const recordLocale = useRecordLocale();
  const resourceViews = useMemo(() => {
    const views = new Map<string, RecordView>();
    for (const record of filteredRecords) {
      views.set(record.id, buildRecordView(record, { locale: recordLocale }));
    }
    return views;
  }, [filteredRecords, recordLocale]);

  const columns = useMemo(
    () => packResourceColumnsForViews(filteredRecords, columnCount, resourceViews),
    [filteredRecords, columnCount, resourceViews],
  );

  return { filteredRecords, visibleIds, resourceViews, columns };
}
