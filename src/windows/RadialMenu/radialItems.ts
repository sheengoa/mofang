// 径向菜单条目映射：三类来源（剪藏记录 / 资源记录 / 快捷输入短语）统一
// 映射为 RadialItem，「最近使用」复用同一套渲染、预览与拖出机制。纯函数
// 模块（2026-11-14 自 index.tsx 拆出，架构守卫规则 27 行数上限）——无
// hook、无副作用；index 以 useMemo 包裹保持原缓存行为。

import type { TFunction } from "i18next";
import { isContentPreviewAvailable } from "../../domain/preview";
import { buildRecordView } from "../../domain/recordView";
import { isResourceRecord, recordMatchesCategory, RECORD_CATEGORY_KEYS, recordUsageTime, resourceGroupLeafLabel, resourceMediaVersion } from "../../domain/records";
import { getClipboardRadialDragKind, getPhraseRadialDragKind } from "../../utils/radialDrag";
import { fileMediaKindFromPath } from "../../domain/mediaKind";
import { fileNameFromPath } from "../../domain/fileName";
import { formatRelativeTime } from "../../utils/formatTime";
import { isImageFilePath, ALL_PHRASES_GROUP_ID } from "../../stores/phraseStore";
import { MAX_ITEMS, PHRASES_ALL_LIMIT, type RadialItem } from "./radialShared";
import type { RecordLocaleText } from "../../domain/records";
import type { ClipboardRecord, Phrase } from "../../types";
import type { ClipType } from "../../stores/clipboardStore";

/** 剪藏/资源列表按类型筛选（收藏语义在 recordMatchesCategory 内）。 */
export function filterRecordsByCategory(
  records: ClipboardRecord[],
  clipboardCategory: ClipType,
): ClipboardRecord[] {
  return records.filter((r) => recordMatchesCategory(r, clipboardCategory));
}

/** 分类/分组 chips 选项：剪藏 tab 是记录类别键，快捷输入 tab 是「全部」+
 *  短语分组；资源 tab 的分组下拉另有组件，无 chips。 */
export function buildCategoryOptions(
  activeTab: string,
  phraseGroups: { id: string; name: string }[],
  t: TFunction,
): { key: string; label: string }[] {
  if (activeTab === "clipboard") {
    return RECORD_CATEGORY_KEYS.map((key) => ({ key, label: t(`clipboard.${key}`) }));
  }
  if (activeTab === "phrases") {
    return [
      { key: ALL_PHRASES_GROUP_ID, label: t("clipboard.all") },
      ...phraseGroups.map((g) => ({ key: g.id, label: g.name })),
    ];
  }
  return [];
}

/** 分组 chip 本身即整组操作入口：单击切分组（保留在页面层）、Shift+单击 =
 *  粘贴该组、按住拖动 = 通过 data-radial-* 属性接入的通用拖拽会话原生
 *  拖出该组全部文件。正在浏览某分组子级时，chip 标签显示当前浏览路径，
 *  粘贴/拖出同样只作用于该路径而非顶层分组（pastePath 由页面层算好传入）；
 *  单击切换仍回到 chip 对应的顶层分组。仅真实分组（非"全部"视图）且
 *  groupCount > 0 时挂载拖拽与粘贴能力。 */
export function groupChipDragProps(
  groupPath: string,
  groupCount: number,
): Record<string, string> {
  if (groupCount <= 0) return {};
  return {
    "data-radial-item-id": groupPath,
    "data-radial-drag-kind": "files",
    "data-radial-drag-source": "group",
  };
}

/** 本地关键词过滤的生效范围：剪藏/资源 tab 的搜索词已透传后端
 *  （list_clipboard_records 的 search 参数——正文/路径/备注/文件正文
 *  匹配，与主窗口资源页同链路），本地不再二次过滤——仅文件正文命中的
 *  条目预览字段不含关键词，本地过滤会把它们误删。快捷输入短语全量在
 *  本地（list_phrases 返回全文），保持本地过滤。 */
export function radialLocalSearchQuery(activeTab: string, searchQuery: string): string {
  return activeTab === "phrases" ? searchQuery : "";
}

/** 本地关键词过滤（快捷输入短语；剪藏/资源 tab 的词已透传后端，经
 *  radialLocalSearchQuery 归空后走到这里的恒为空词）：大小写不敏感子串
 *  匹配条目主文本，兼及备注 title 与资源摘要 resourceSummary。空词原样
 *  返回（同一数组，不触发下游 memo 抖动）。与主窗口 recordMatchesSearch
 *  同语义子串匹配。 */
export function filterItemsByQuery(items: RadialItem[], query: string): RadialItem[] {
  const q = query.trim().toLowerCase();
  if (!q) return items;
  return items.filter((item) =>
    item.content.toLowerCase().includes(q)
    || (item.title ?? "").toLowerCase().includes(q)
    || (item.resourceSummary ?? "").toLowerCase().includes(q),
  );
}

/** 三类来源统一映射为条目列表（activeTab 决定来源与展示形态）。
 *  searchQuery 非空时在映射结果上做关键词过滤（filterItemsByQuery）。 */
export function buildRadialItems({
  activeTab,
  records,
  filteredRecords,
  resourceGroup,
  phrases,
  phraseGroupId,
  recordLocale,
  searchQuery,
  t,
}: {
  activeTab: string;
  records: ClipboardRecord[];
  /** 剪藏 tab 的类型筛选结果（filterRecordsByCategory 的产物）。 */
  filteredRecords: ClipboardRecord[];
  resourceGroup: string | null;
  phrases: Phrase[];
  phraseGroupId: string | null;
  recordLocale: RecordLocaleText;
  searchQuery: string;
  t: TFunction;
}): RadialItem[] {
  const recordToRadialItem = (r: ClipboardRecord): RadialItem => {
    if (isResourceRecord(r)) {
      const item = buildRecordView(r, { locale: recordLocale });
      const resourceKind = item.kind;
      const resourcePath = item.resourcePath ?? r.content;
      const resourceTitle = item.title;
      // 有文件承载的文本资源预览读文件全文（含编辑后 type 转为 text 的记录），
      // 摘要只用于无文件承载的纯文本资源。
      const resourceSummary = item.textPreviewPath ? undefined : item.summary;
      return {
        id: r.id,
        content: resourceTitle,
        type: r.type,
        createdAt: r.created_at,
        contentTruncated: r.content_truncated,
        previewAvailable: resourceKind === "image"
          || resourceKind === "text"
          || resourceKind === "video"
          || resourceKind === "audio",
        dragKind: getClipboardRadialDragKind(r.type, r.has_images),
        dragSource: "clipboard",
        // 文件承载的文本资源（含编辑后 type 为 text 的记录）拖出其 backing 文件。
        dragPath: r.drag_path || item.textPreviewPath || (r.type === "file" ? resourcePath : undefined),
        isResource: true,
        resourceKind,
        resourcePath,
        textPreviewPath: item.textPreviewPath ?? undefined,
        resourceVersion: resourceMediaVersion(r),
        resourceTitle,
        resourceSummary,
        useCount: r.use_count,
      };
    }
    return {
      id: r.id,
      content: r.type === "image"
        ? `[${t("clipboard.image")}]`
        : r.type === "file"
          ? fileNameFromPath(r.content)
          : r.is_api_key
            ? r.key_preview || r.content
            : r.content,
      type: r.type,
      filePath: r.type === "file" ? r.content : undefined,
      fileMediaKind: r.type === "file" ? fileMediaKindFromPath(r.content) : undefined,
      createdAt: r.created_at,
      contentTruncated: r.content_truncated,
      previewAvailable: isContentPreviewAvailable({
        type: r.type,
        contentTruncated: r.content_truncated,
        hasImages: r.has_images,
      }, r.content.length > 300),
      dragKind: getClipboardRadialDragKind(r.type, r.has_images),
      dragSource: "clipboard",
      dragPath: r.drag_path,
      useCount: r.use_count,
      pinned: Boolean(r.pinned),
    };
  };

  const phraseToRadialItem = (p: Phrase): RadialItem => ({
    id: p.id,
    content: p.input_type === "file"
      ? fileNameFromPath(p.source_path || p.content)
      : p.content,
    type: p.input_type === "file" ? "file" : "phrase",
    imagePath:
      p.input_type === "file" && isImageFilePath(p.content) ? p.content : undefined,
    title: p.title,
    previewAvailable: isContentPreviewAvailable({
      type: p.input_type,
    }, p.content.length > 300),
    dragKind: getPhraseRadialDragKind(p.input_type),
    dragSource: "phrase",
    dragPath: p.input_type === "file" ? p.content : undefined,
    useCount: p.use_count,
  });

  // 「全部」视图：跨分组聚合，条目带来源分组标签与相对使用时间，
  // 未使用过的短语以分隔线垫底（后端已按此顺序返回，这里只做展示映射）。
  const allViewUsedAtLabel = (p: Phrase): string =>
    p.last_used_at ? formatRelativeTime(p.last_used_at) : t("phrases.neverUsed");
  const phraseSourceLabel = (p: Phrase): string =>
    p.group_name ? `${t("tabs.phrases")} · ${p.group_name}` : t("tabs.phrases");

  const buildAllPhraseItems = (list: Phrase[]): RadialItem[] => {
    const toItem = (p: Phrase): RadialItem => ({
      ...phraseToRadialItem(p),
      usedAtLabel: allViewUsedAtLabel(p),
      sourceLabel: phraseSourceLabel(p),
    });
    // 未使用过的短语按「分组顺序 + 组内手动顺序」垫底（不加分隔线，
    // 与剪切板 / 资源「全部」视图形态统一）。
    const used = list.filter((p) => (p.last_used_at ?? "") !== "");
    const unused = list.filter((p) => (p.last_used_at ?? "") === "");
    return [...used.map(toItem), ...unused.map(toItem)];
  };

  // 「全部」视图条目形态全区一致：相对使用时间 + 来源标签
  // （快捷输入 · 分组 / 资源 · 分组；剪切板无分组概念不显示标签）。
  const usageTimeLabel = (r: ClipboardRecord): string =>
    formatRelativeTime(recordUsageTime(r.last_used_at, r.created_at));

  const built = activeTab === "clipboard"
    ? filteredRecords.slice(0, MAX_ITEMS).map((r) => ({
        ...recordToRadialItem(r),
        usedAtLabel: usageTimeLabel(r),
      }))
    : activeTab === "resources"
      ? records
          .filter((r) => isResourceRecord(r))
          .slice(0, MAX_ITEMS)
          .map((r) => {
            const item = recordToRadialItem(r);
            if (resourceGroup !== null) {
              // 分组浏览保持原样：不带使用时间标签、来源标签与次数徽标。
              return { ...item, useCount: undefined };
            }
            const leaf = resourceGroupLeafLabel(r.resource_group);
            return {
              ...item,
              usedAtLabel: usageTimeLabel(r),
              sourceLabel: leaf
                ? `${t("tabs.resources")} · ${leaf}`
                : t("tabs.resources"),
            };
          })
      : activeTab === "phrases"
        ? phraseGroupId === ALL_PHRASES_GROUP_ID
          ? buildAllPhraseItems(phrases).slice(0, PHRASES_ALL_LIMIT)
          : phrases.map(phraseToRadialItem)
        : [];
  return filterItemsByQuery(built, searchQuery);
}
