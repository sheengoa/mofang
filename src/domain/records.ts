// 领域层：记录语义与能力判定（全项目唯一事实源）。
// 「这条记录是什么资源 / 能否展开预览 / 怎么粘贴 / 显示什么标题」的规则
// 全部定义在此，均为纯函数（可独立单测）；UI 与 recordView 只调用不判定。
import type { ClipboardRecord, Phrase } from "../types";
import { fileNameFromPath, getResourceFileName, hasCustomResourceFileName } from "./fileName";
import {
  fileMediaKindFromPath,
  inferResourceMediaKind,
  isTextPreviewableFile,
} from "./mediaKind";

/** 多选批量粘贴的单条归类：文本类条目按选择顺序合并为一段文本，
 * 文件类条目（含图片/视频/音频，以其文件路径进列表）进文件列表，
 * 一次剪贴板事务同时提供两种格式由目标应用自取。图文暂存记录
 * （正文含 [Image #N] 占位符、附件由暂存命令整体管理）不可归并，
 * 保持逐条粘贴兜底。判定与既有单条粘贴路由同源：文件承载的文本
 * 资源按内容归文本类，剪切板图片记录/图片文件短语按文件归文件类
 * （多选下以文件身份贴出，单条粘贴仍走位图通道不变）。 */
export type MultiPasteItemClass = "text" | "file" | "unmergeable";

export function classifyMultiPasteRecord(
  record: Pick<
    ClipboardRecord,
    "type" | "content" | "has_images" | "group_name" | "storage_mode" | "resource_kind"
  >,
): MultiPasteItemClass {
  if (record.has_images) return "unmergeable";
  if (record.type === "text" || record.type === "link") return "text";
  return isFileBackedTextResource(record) ? "text" : "file";
}

export function classifyMultiPastePhrase(
  phrase: Pick<Phrase, "input_type">,
): MultiPasteItemClass {
  return phrase.input_type === "text" ? "text" : "file";
}

export function isResourceRecord(
  record: Pick<ClipboardRecord, "group_name" | "storage_mode">,
): boolean {
  return record.storage_mode === "resource";
}

// 文件承载的文本资源：以文件形态存储、媒体类型为文本的资源记录（新建窗口
// 保存的 .txt/.md 与资源库中自动发现的文本文件）。content 存的是文件路径
// 或截断预览，再次使用时必须读取文件内容按文本粘贴，而不是把文件粘出去。
export function isFileBackedTextResource(
  record: Pick<
    ClipboardRecord,
    "type" | "content" | "resource_kind" | "storage_mode" | "group_name"
  >,
): boolean {
  return record.type === "file" && isResourceRecord(record) && inferResourceMediaKind(record) === "text";
}

/** 记录能否在新建窗口「已有内容」编辑器中打开编辑（全项目唯一判定）：
 * 数据库承载的纯文本/链接 + 文件承载的文本资源。后者启动归一后
 * type='file'、content=文件路径——正文在文件里，经 read_resource_text_detail
 * 回填（回归锚点：下拉曾按 type==='text'||'link' 过滤，把归一后的全部
 * 文本资源滤成恒空「当前没有可编辑的资源」）。媒体与普通文件无正文
 * 可编辑；文件已缺失（resource_missing）同样排除，走资源库缺失追溯。 */
export function stashRecordEditable(
  record: Pick<
    ClipboardRecord,
    "type" | "content" | "resource_kind" | "storage_mode" | "group_name" | "resource_path"
  > & { resource_missing?: boolean },
): boolean {
  if (record.resource_missing === true) return false;
  if (record.type === "text" || record.type === "link") return true;
  return isFileBackedTextResource(record);
}

/** 记录正文能否在本体上直接编辑（列表卡「编辑内容」入口的判定）：
 * 仅数据库承载的纯文本/链接；资源承载文本在资源详情页编辑（内容在
 * 文件里），文件承载文本同由资源域管理；图文暂存记录的正文含
 * [Image #N] 占位符，须由新建窗口的图文编辑器维护，简单文本框会破坏
 * 占位符与附件的映射。 */
export function recordTextEditable(
  record: Pick<ClipboardRecord, "type" | "group_name" | "storage_mode" | "has_images">,
): boolean {
  return (
    (record.type === "text" || record.type === "link") &&
    !record.has_images &&
    !isResourceRecord(record)
  );
}

/** 资源文本预览的取材路径：有文本文件承载（resource_path 指向文本扩展名）
 * 时返回该路径，卡片/径向条目读文件全文；无文件承载的纯文本资源返回
 * null（展示改用摘要）。
 * 与 isFileBackedTextResource（粘贴/展开判定）刻意解耦：详情页编辑保存
 * （write_resource_text_content）会把记录 type 从 file 转为 text、content
 * 存全文，此时本判定仍应命中 backing 文件——文件是全文的唯一事实来源。 */
export function resourceTextPreviewPath(
  record: Pick<ClipboardRecord, "type" | "content" | "resource_path" | "storage_mode">,
): string | null {
  if (!isResourceRecord(record)) return null;
  const path = record.type === "file"
    ? record.resource_path || record.content
    : record.resource_path ?? "";
  return path && isTextPreviewableFile(path) ? path : null;
}

export function getResourcePath(
  record: Pick<ClipboardRecord, "type" | "content" | "resource_path">,
): string {
  return record.type === "file" || record.type === "image"
    ? record.resource_path || record.content
    : record.content;
}

/** 资源文件的媒体版本（文件修改毫秒，后端查询时 stat）：媒体 URL 与
 *  进程内缓存键的组成部分。文件被覆盖保存后版本变化，WebView 图片缓存、
 *  进程内缩略图缓存等以新键重新取数，旧图不再残留；无版本的记录
 *  （应用内剪切板媒体、无 stat 信息）返回 undefined，URL 保持原样。 */
export function resourceMediaVersion(
  record: Pick<ClipboardRecord, "resource_modified">,
): string | undefined {
  return record.resource_modified && record.resource_modified > 0
    ? String(record.resource_modified)
    : undefined;
}

/** 标题/摘要的 i18n 兜底文案：由调用方注入（domain 不依赖 i18n）。
 *  缺省值为中文历史行为，英文界面必须显式传入。 */
export interface RecordLocaleText {
  /** 图片占位词（"图片" / "Image"）：显示名与摘要占位共用。 */
  imagePlaceholder?: string;
  /** 视频占位词（"视频" / "Video"）：显示名与摘要的 [Video #N] 占位共用。 */
  videoPlaceholder?: string;
  /** 文件占位词（"文件" / "File"）：显示名与摘要的 [File #N] 占位共用。 */
  filePlaceholder?: string;
  /** 无首行文本记录的兜底标题。 */
  textFallbackTitle?: string;
  /** 链接记录的兜底标题。 */
  linkFallbackTitle?: string;
}

/** 暂存正文里的附件 token（\uFFFC / 字面 [Image|Video|File #N]）→ 可读
 *  占位词。弹窗保存的记录以字面 token 落库、监控采集的图文暂存以 \uFFFC
 *  落库，两种形态在显示面（卡片标题/紧凑条正文/摘要）统一换成占位词——
 *  内部序列化标记不外漏。纯文本无 token 时原样返回（替换均无命中）。 */
export function replaceStashAttachmentTokens(
  content: string,
  placeholders: { image: string; video: string; file: string },
): string {
  return content
    .replaceAll("\uFFFC", `[${placeholders.image}]`)
    .replace(/\[Image #\d+\]/g, `[${placeholders.image}]`)
    .replace(/\[Video #\d+\]/g, `[${placeholders.video}]`)
    .replace(/\[File #\d+\]/g, `[${placeholders.file}]`);
}

export function getResourceTitle(
  record: (Pick<ClipboardRecord, "type" | "content" | "resource_kind" | "resource_path"> & { id?: string }),
  kind = inferResourceMediaKind(record),
  locale?: RecordLocaleText,
): string {
  const resourcePath = record.type === "file" ? record.resource_path || record.content : record.content;
  if (record.type === "file" && (record.resource_kind || kind === "text")) {
    return getResourceFileName(resourcePath);
  }
  if (kind === "image" && record.type === "image") return getResourceFileName(record.content);
  if (kind === "video" || kind === "audio" || kind === "file") {
    return getResourceFileName(resourcePath);
  }

  // 文件承载的文本资源被用户重命名过后，标题以文件名为准（原首行不再是用户命名）。
  if (hasCustomResourceFileName(record)) {
    return getResourceFileName(record.resource_path ?? "");
  }

  const firstLine = record.content
    .replaceAll("\uFFFC", "")
    .replace(/\[Image #\d+\]/g, "")
    .replace(/\[Video #\d+\]/g, "")
    .replace(/\[File #\d+\]/g, "")
    .split(/\r?\n/)
    .map((line) => line.trim())
    .find(Boolean);
  if (firstLine) return firstLine.slice(0, 80);
  // 兜底标题由调用方注入（domain 不依赖 i18n）；缺省保留中文历史行为。
  return record.type === "link"
    ? locale?.linkFallbackTitle ?? "链接内容"
    : locale?.textFallbackTitle ?? "文本内容";
}

/** 「全部」视图的使用时间来源：最近使用时间，从未使用过回退创建时间。
 *  剪切板卡片、资源卡片与径向菜单条目的时间标签统一取值入口。 */
export function recordUsageTime(
  lastUsedAt: string | null | undefined,
  createdAt: string,
): string {
  return lastUsedAt || createdAt;
}

/** 资源分组标签的末级名称（「货物素材/模板」→「模板」；未分组返回 null）。 */
export function resourceGroupLeafLabel(
  group: string | null | undefined,
): string | null {
  if (!group) return null;
  return group.split("/").filter(Boolean).pop() ?? null;
}

export function getResourceSummary(
  record: Pick<ClipboardRecord, "type" | "content">,
  imagePlaceholder = "图片",
  locale?: Pick<RecordLocaleText, "videoPlaceholder" | "filePlaceholder">,
): string {
  const summary = replaceStashAttachmentTokens(record.content, {
    image: imagePlaceholder,
    video: locale?.videoPlaceholder ?? "视频",
    file: locale?.filePlaceholder ?? "文件",
  })
    .replace(/\s+/g, " ")
    .trim();
  return summary.length > 180 ? `${summary.slice(0, 180)}…` : summary;
}

// 文本记录展开预览的判定：后端截断标记、超长正文、超过行数阈值任一命中。
/** file 记录的媒体视觉细分；非 file 记录返回 null（type 判定留在 records，recordView 禁止）。 */
export function recordFileMediaKind(
  record: Pick<ClipboardRecord, "type" | "content">,
): "video" | "audio" | "image" | null {
  return record.type === "file" ? fileMediaKindFromPath(record.content) : null;
}

/** 条目显示文本：三窗口统一规则（收口原主窗口/径向菜单两套实现）。
 *  imagePlaceholder 由调用方传入（如 t("clipboard.image")），domain 不依赖
 *  i18n；视频/文件占位词经 locale 可选注入（缺省中文历史行为）。图文暂存
 *  记录的正文 token 占位化——卡片标题/紧凑条渲染原文，序列化标记不外漏。 */
export function recordDisplayName(
  record: Pick<ClipboardRecord, "type" | "content" | "is_api_key" | "key_preview">,
  imagePlaceholder: string,
  locale?: Pick<RecordLocaleText, "videoPlaceholder" | "filePlaceholder">,
): string {
  if (record.type === "image") return `[${imagePlaceholder}]`;
  if (record.type === "file") return fileNameFromPath(record.content);
  if (record.is_api_key) return record.key_preview || record.content;
  return replaceStashAttachmentTokens(record.content, {
    image: imagePlaceholder,
    video: locale?.videoPlaceholder ?? "视频",
    file: locale?.filePlaceholder ?? "文件",
  });
}

// ── 类别过滤（全项目唯一实现：主窗口 / 径向菜单 / store 共用）──
// 「A 界面有、B 界面没有」类缺陷的根因是各窗口各自内联一份类别过滤：
// 收藏（favorites）上线时只改了主窗口副本，径向菜单与 store 副本漏改。
// 类别键序也在此定义，两处类别 chips 从同一来源映射标签。

/** 剪切板记录的展示类别键序（不含资源面板专用的 "resources"）。 */
export const RECORD_CATEGORY_KEYS = [
  "all",
  "favorites",
  "text",
  "image",
  "link",
  "file",
] as const;

/** 记录类别："resources" 是资源视图的专用类别，不在展示键序内。 */
export type RecordCategory = (typeof RECORD_CATEGORY_KEYS)[number] | "resources";

/** 资源记录 × 分组路径匹配（null = 不限分组）。 */
export function matchesResourceGroup(
  record: Pick<ClipboardRecord, "resource_folder" | "resource_group">,
  resourceGroup: string | null,
): boolean {
  if (resourceGroup === null) return true;

  const recordFolder = record.resource_folder ?? record.resource_group;
  if (recordFolder === undefined || recordFolder === null) return false;

  const normalizedFolder = recordFolder.replace(/\\/g, "/");
  const normalizedGroup = resourceGroup.replace(/\\/g, "/");
  if (normalizedGroup === "") return normalizedFolder === "";
  return normalizedFolder === normalizedGroup
    || normalizedFolder.startsWith(`${normalizedGroup}/`);
}

/** 记录 × 类别匹配判定（含收藏浮顶与资源分组语义）。 */
export function recordMatchesCategory(
  record: ClipboardRecord,
  category: RecordCategory,
  resourceGroup: string | null = null,
): boolean {
  if (category === "all") return !isResourceRecord(record);
  if (category === "favorites") {
    return !isResourceRecord(record) && Boolean(record.pinned);
  }
  if (category === "resources") {
    return isResourceRecord(record)
      && matchesResourceGroup(record, resourceGroup);
  }
  return !isResourceRecord(record) && record.type === category;
}
