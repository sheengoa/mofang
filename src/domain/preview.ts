// 领域层：记录/短语预览 segments 的构建与可用性判定（全项目唯一事实源）。
// 径向菜单预览面板、资源详情页与主窗口展开预览共用 loadRecordPreviewSegments。
import { invoke } from "@tauri-apps/api/core";
import type { ClipboardRecord } from "../types";
import { getResourceFileName } from "./fileName";
import { fileMediaKindFromPath, getResourceExtension, TEXT_EXTENSIONS } from "./mediaKind";

// 预览条带的设计像素宽度：后端开窗时按 440 × scale × dpi 一次性预留条带
// （见 src-tauri show_radial_menu 的 preferred_strip），前端展开面板以此为
// 名义宽度，两处必须同步修改。
export const RADIAL_PREVIEW_WIDTH = 440;

export type RadialPreviewDirection = "left" | "right";

export type RadialPreviewSegment =
  | { type: "text"; content: string }
  | { type: "image"; path: string; version?: string }
  | { type: "video"; path: string; version?: string }
  | { type: "audio"; path: string; version?: string }
  | { type: "file"; name: string; path: string };

export const STASH_IMAGE_PLACEHOLDER = "\uFFFC";

/** 单媒体文档判定（两族切段通用）：切段恰好含一个媒体段、其余文本均为
 *  空白——「一张图/一段视频 + 无正文」的文档按媒体本体直接预览，而不是
 *  一颗胶囊（2026-11-22 用户定案「单张图片正常预览即可」）。返回那个
 *  媒体段；多段混排或含实质文本返回 null（走段落流胶囊）。 */
export function singleMediaSegment<T>(
  segments: T[],
  kindOf: (segment: T) => string,
  textOf: (segment: T) => string | null,
): T | null {
  let media: T | null = null;
  let count = 0;
  for (const segment of segments) {
    const kind = kindOf(segment);
    if (kind === "text") {
      const text = textOf(segment);
      if (text !== null && text.trim().length > 0) return null;
      continue;
    }
    count += 1;
    media = segment;
  }
  return count === 1 ? media : null;
}

/** 预览切段 → 段落流（径向/完整内容面板）：text 段按换行拆行、媒体段
 *  内联到当前行——与详情页 groupResourceMarkdownFlow 同语义，胶囊回到
 *  粘贴时的行内位置而不是逐个独占一行（2026-11-22 用户实测反馈）。
 *  空行产出空数组（渲染方以 <br> 兜行高）。 */
export function groupRadialPreviewFlowLines(
  segments: RadialPreviewSegment[],
): RadialPreviewSegment[][] {
  const lines: RadialPreviewSegment[][] = [[]];
  for (const segment of segments) {
    if (segment.type === "text") {
      segment.content.split("\n").forEach((part, index) => {
        if (index > 0) lines.push([]);
        if (part.length > 0) lines[lines.length - 1]!.push({ type: "text", content: part });
      });
      continue;
    }
    lines[lines.length - 1]!.push(segment);
  }
  return lines;
}

// 详情页大文本的分块渲染粒度：正文切成固定字符数的块，块级挂 CSS
// content-visibility: auto，浏览器只排版视口内的块——全文完整展示而
// 不拖垮排版的唯一途径（数据全在内存，DOM 只画可视区）。
export const TEXT_DETAIL_CHUNK_CHARS = 100_000;

// 块级高度估算的每行字符数（content-visibility 的 contain-intrinsic-size
// 配合 CSS 1.9em 行高配对，详情页正文与版本预览分支共用）。
export const TEXT_DETAIL_CHUNK_CHARS_PER_LINE = 72;

/**
 * 把全文按固定字符数切块（详情页分块虚拟渲染用）。边界向后避开
 * UTF-16 代理对，任何字符都不会被切进两个块；块顺序拼接与原文严格
 * 相等。短文本原样返回单块。
 */
export function splitTextChunks(content: string): string[] {
  if (content.length <= TEXT_DETAIL_CHUNK_CHARS) return [content];
  const chunks: string[] = [];
  for (let start = 0; start < content.length;) {
    let end = start + TEXT_DETAIL_CHUNK_CHARS;
    if (end < content.length) {
      const code = content.charCodeAt(end);
      // 边界落在低代理位：上一字符的代理对被切开，回退一位。
      if (code >= 0xdc00 && code <= 0xdfff) end -= 1;
    } else {
      end = content.length;
    }
    chunks.push(content.slice(start, end));
    start = end;
  }
  return chunks;
}

interface ContentPreviewCandidate {
  type: string;
  contentTruncated?: boolean;
  hasImages?: boolean;
}

export function isContentPreviewAvailable(
  candidate: ContentPreviewCandidate,
  isClipped: boolean,
) {
  if (
    candidate.hasImages
    || candidate.type === "text"
    || candidate.type === "image"
    || candidate.type === "link"
    || candidate.type === "file"
    || candidate.type === "phrase"
  ) return true;
  return Boolean(candidate.contentTruncated || isClipped);
}

function pushText(segments: RadialPreviewSegment[], content: string) {
  if (content) segments.push({ type: "text", content });
}

/** attachments 拆分约定：图片在前、视频居中、文件在后，分界 = 正文中的
 *  图片占位符数量（\uFFFC 或按序消费的字面 [Image #N] 计数）+ 视频占位
 *  符数量（按序消费的 [Video #N] 计数——与保存校验同构，正文里用户手打
 *  的更高编号字面量不会误计）。旧记录（图片+文件两类）无视频 token，
 *  视频段恒空，天然兼容。 */
export function splitStashAttachments(
  content: string,
  attachments: string[],
): { imagePaths: string[]; videoPaths: string[]; filePaths: string[] } {
  const imageCount = content.includes(STASH_IMAGE_PLACEHOLDER)
    ? [...content].filter((character) => character === STASH_IMAGE_PLACEHOLDER).length
    : (() => {
        let remaining = content;
        let count = 0;
        for (;;) {
          const token = `[Image #${count + 1}]`;
          const position = remaining.indexOf(token);
          if (position === -1) break;
          remaining = remaining.slice(position + token.length);
          count += 1;
        }
        return count;
      })();
  const videoCount = (() => {
    let remaining = content;
    let count = 0;
    for (;;) {
      const token = `[Video #${count + 1}]`;
      const position = remaining.indexOf(token);
      if (position === -1) break;
      remaining = remaining.slice(position + token.length);
      count += 1;
    }
    return count;
  })();
  const imageSplit = Math.min(imageCount, attachments.length);
  const videoSplit = Math.min(imageSplit + videoCount, attachments.length);
  return {
    imagePaths: attachments.slice(0, imageSplit),
    videoPaths: attachments.slice(imageSplit, videoSplit),
    filePaths: attachments.slice(videoSplit),
  };
}

export function buildRadialPreviewSegments(
  content: string,
  imagePaths: string[],
  videoPaths: string[] = [],
  filePaths: string[] = [],
): RadialPreviewSegment[] {
  if (imagePaths.length === 0 && videoPaths.length === 0 && filePaths.length === 0) {
    return [{ type: "text", content }];
  }

  const usesObjectPlaceholders = content.includes(STASH_IMAGE_PLACEHOLDER);
  const imageToken = (index: number) => usesObjectPlaceholders
    ? STASH_IMAGE_PLACEHOLDER
    : `[Image #${index + 1}]`;
  const videoToken = (index: number) => `[Video #${index + 1}]`;
  const fileToken = (index: number) => `[File #${index + 1}]`;

  // 图片、视频与文件占位符可任意交错：每轮消费剩余正文中先出现的那个；
  // 缺 token 的附件容错追加到末尾（预览是只读展示，尽量不丢信息）。
  const segments: RadialPreviewSegment[] = [];
  let remaining = content;
  let imageIndex = 0;
  let videoIndex = 0;
  let fileIndex = 0;
  for (;;) {
    const imageAt = imageIndex < imagePaths.length
      ? remaining.indexOf(imageToken(imageIndex))
      : -1;
    const videoAt = videoIndex < videoPaths.length
      ? remaining.indexOf(videoToken(videoIndex))
      : -1;
    const fileAt = fileIndex < filePaths.length
      ? remaining.indexOf(fileToken(fileIndex))
      : -1;
    if (imageAt === -1 && videoAt === -1 && fileAt === -1) break;
    const takeImage = imageAt !== -1 && (videoAt === -1 || imageAt <= videoAt)
      && (fileAt === -1 || imageAt <= fileAt);
    const takeVideo = !takeImage && videoAt !== -1
      && (fileAt === -1 || videoAt <= fileAt);
    if (takeImage) {
      pushText(segments, remaining.slice(0, imageAt));
      segments.push({ type: "image", path: imagePaths[imageIndex] });
      remaining = remaining.slice(imageAt + imageToken(imageIndex).length);
      imageIndex += 1;
    } else if (takeVideo) {
      pushText(segments, remaining.slice(0, videoAt));
      segments.push({ type: "video", path: videoPaths[videoIndex] });
      remaining = remaining.slice(videoAt + videoToken(videoIndex).length);
      videoIndex += 1;
    } else {
      pushText(segments, remaining.slice(0, fileAt));
      const path = filePaths[fileIndex];
      segments.push({ type: "file", name: getResourceFileName(path), path });
      remaining = remaining.slice(fileAt + fileToken(fileIndex).length);
      fileIndex += 1;
    }
  }
  pushText(segments, remaining);
  imagePaths.slice(imageIndex).forEach((path) => segments.push({ type: "image", path }));
  videoPaths.slice(videoIndex).forEach((path) => segments.push({ type: "video", path }));
  filePaths.slice(fileIndex).forEach((path) => {
    segments.push({ type: "file", name: getResourceFileName(path), path });
  });
  return segments;
}

// 暂存图文记录的图片附件列表（仅截断的 stash 记录需要读取）。
function getStashImages(id: string): Promise<string[]> {
  return invoke<string[]>("get_stash_record_images", { id });
}

// ── 文件承载 .md 的图片/附件引用反解析（资源详情页图文混排展示）──
// 写端格式由 render_resource_markdown（src-tauri/src/clipboard/clipboard/resource_write.rs）生成：
// 图片 `![截图 N](rel)`、文件 `[附件 N](rel)`，路径原样内插无转义；
// rel 相对 .md 所在目录（`../`×分组深度 + `.copy-creator/attachments/…`）。
// 宽松匹配 ref 到首个 `)`：路径含空格可用，极端括号命名会截断路径退化为
// 加载失败，由图片组件的失败兜底承接。

export type ResourceMarkdownSegment =
  | { kind: "text"; text: string; start: number }
  | { kind: "image"; path: string; alt: string; start: number; end: number }
  | { kind: "video"; path: string; index: number; start: number; end: number }
  | { kind: "file"; path: string; name: string; index: number; start: number; end: number };

const MD_IMAGE_REF_PATTERN = /!\[([^\]\n]*)\]\(([^)\n]+)\)/g;
const MD_VIDEO_REF_PATTERN = /\[视频 (\d+)\]\(([^)\n]+)\)/g;
const MD_FILE_REF_PATTERN = /\[附件 (\d+)\]\(([^)\n]+)\)/g;

/** 相对引用 → 绝对路径：以 baseDir（.md 所在目录）为基，归一反斜杠与
 *  ./ ../ 段；baseDir 缺省或引用本身是绝对路径时原样（归一反斜杠）返回。 */
export function resolveRelativeResourceRef(
  baseDir: string | null | undefined,
  ref: string,
): string {
  const normalized = ref.replace(/\\/g, "/");
  if (!baseDir) return normalized;
  if (
    normalized.startsWith("/")
    || /^[a-zA-Z]:\//.test(normalized)
    || /^(https?|data|blob|file):/i.test(normalized)
  ) {
    return normalized;
  }
  const absolute = baseDir.startsWith("/");
  const joined = `${baseDir.replace(/\/+$/, "")}/${normalized}`;
  const parts: string[] = [];
  for (const part of joined.split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") {
      // 逐级回退；根上的 .. 无处可退时丢弃（与常见路径归一语义一致）。
      if (parts.length > 0) parts.pop();
      continue;
    }
    parts.push(part);
  }
  return `${absolute ? "/" : ""}${parts.join("/")}`;
}

/** 把 .md 全文切成 text/image/file 段（详情页图文混排）。text 段携带
 *  原文偏移 start（标注子系统按全文偏移计算）；全文无任何引用时返回
 *  空数组——调用方据此回退纯文本渲染路径，零行为变化。 */
export function parseResourceMarkdownSegments(
  content: string,
  markdownPath?: string,
): ResourceMarkdownSegment[] {
  interface RefMatch {
    start: number;
    end: number;
    segment: ResourceMarkdownSegment;
  }
  const dir = markdownPath
    ? (() => {
        const normalized = markdownPath.replace(/\\/g, "/");
        const index = normalized.lastIndexOf("/");
        return index > 0 ? normalized.slice(0, index) : undefined;
      })()
    : undefined;

  const matches: RefMatch[] = [];
  for (const match of content.matchAll(MD_IMAGE_REF_PATTERN)) {
    matches.push({
      start: match.index,
      end: match.index + match[0].length,
      segment: {
        kind: "image",
        path: resolveRelativeResourceRef(dir, match[2]),
        alt: match[1],
        start: match.index,
        end: match.index + match[0].length,
      },
    });
  }
  for (const match of content.matchAll(MD_VIDEO_REF_PATTERN)) {
    matches.push({
      start: match.index,
      end: match.index + match[0].length,
      segment: {
        kind: "video",
        path: resolveRelativeResourceRef(dir, match[2]),
        // 引用自带的视频序号（写端按视频顺序编号）——展示用编号。
        index: Number(match[1]),
        start: match.index,
        end: match.index + match[0].length,
      },
    });
  }
  for (const match of content.matchAll(MD_FILE_REF_PATTERN)) {
    matches.push({
      start: match.index,
      end: match.index + match[0].length,
      segment: {
        kind: "file",
        path: resolveRelativeResourceRef(dir, match[2]),
        name: getResourceFileName(match[2]),
        // 引用自带的附件序号（写端按附件顺序编号）——胶囊展示用编号，
        // 原名走 tooltip。
        index: Number(match[1]),
        start: match.index,
        end: match.index + match[0].length,
      },
    });
  }
  if (matches.length === 0) return [];

  matches.sort((left, right) => left.start - right.start);
  const segments: ResourceMarkdownSegment[] = [];
  let cursor = 0;
  for (const match of matches) {
    // 交叉容错（畸形嵌套理论上不存在于写端格式）：重叠的丢弃靠后的。
    if (match.start < cursor) continue;
    if (match.start > cursor) {
      segments.push({ kind: "text", text: content.slice(cursor, match.start), start: cursor });
    }
    segments.push(match.segment);
    cursor = match.end;
  }
  if (cursor < content.length) {
    segments.push({ kind: "text", text: content.slice(cursor), start: cursor });
  }
  return segments;
}

/** 引用切段 → 段落流（详情页混排与文本卡片共用）：text 段按换行拆行，
 *  媒体段内联到当前行尾——粘贴时图片/视频/文件的 token 就在行内（无
 *  换行），渲染必须保持原排版而不是把胶囊逐个拆成独立块。空行（连续
 *  换行）产出空数组行，渲染方以 <br> 兜住行高；text item 携带全文偏移
 *  start（标注划选换算沿用 data-chunk-start 体系）。 */
export type ResourceMarkdownFlowItem =
  | { kind: "text"; text: string; start: number }
  | { kind: "image"; path: string; alt: string }
  | { kind: "video"; path: string }
  | { kind: "file"; path: string; name: string };

export function groupResourceMarkdownFlow(
  segments: ResourceMarkdownSegment[],
): ResourceMarkdownFlowItem[][] {
  const lines: ResourceMarkdownFlowItem[][] = [[]];
  for (const segment of segments) {
    if (segment.kind !== "text") {
      lines[lines.length - 1].push(
        segment.kind === "image"
          ? { kind: "image", path: segment.path, alt: segment.alt }
          : segment.kind === "video"
            ? { kind: "video", path: segment.path }
            : { kind: "file", path: segment.path, name: segment.name },
      );
      continue;
    }
    const parts = segment.text.split("\n");
    let consumed = 0;
    parts.forEach((part, index) => {
      if (index > 0) {
        consumed += 1; // 换行符本身
        lines.push([]);
      }
      if (part.length > 0) {
        lines[lines.length - 1].push({ kind: "text", text: part, start: segment.start + consumed });
        consumed += part.length;
      }
    });
  }
  return lines;
}

/** 资源 .md 预览文本 → 径向预览段：引用切段映射为交错段（与详情页同族
 *  的胶囊形态），无任何引用回退整段文本（零行为变化）。径向条目预览的
 *  文本取材分支消费（useRadialPreview）。 */
export function resourceTextToRadialSegments(
  content: string,
  markdownPath?: string,
): RadialPreviewSegment[] {
  const mdSegments = parseResourceMarkdownSegments(content, markdownPath);
  if (!mdSegments.some((mdSegment) => mdSegment.kind !== "text")) {
    return [{ type: "text", content }];
  }
  return mdSegments.map((mdSegment) => mdSegment.kind === "text"
    ? { type: "text", content: mdSegment.text }
    : mdSegment.kind === "file"
      ? { type: "file", name: mdSegment.name, path: mdSegment.path }
      : { type: mdSegment.kind, path: mdSegment.path });
}

/** 编辑回填的附件拆分与正文还源（「已有内容」编辑唯一入口）：
 *  - 数据库记录正文含 token（字面 [Image|Video|File #N] / \uFFFC）→ 按
 *    attachments 顺序约定拆分，正文原样；
 *  - 文件承载 .md 的正文是 render_resource_markdown 的引用格式
 *    （![截图 N](rel)/[视频 N](rel)/[附件 N](rel)，无 token）→ 把引用
 *    反解回 token、按引用族拆附件，编辑器往返保存时经 render 链路复原
 *    同格式。回归锚点：直接按 token 拆会把引用式记录的图片/视频附件
 *    全部误归文件类，保存时重复编码成 [附件 N]。
 *  引用族大小：视频/文件取引用最大序号（写端按族顺序编号），图片 =
 *  附件余量（手删个别引用时仍与附件序对齐）；markdownPath 缺省或无
 *  附件时恒走 token 分支（零改动）。 */
export function resolveStashEditSource(
  content: string,
  attachments: string[],
  markdownPath?: string,
): { content: string; imagePaths: string[]; videoPaths: string[]; filePaths: string[] } {
  const segments = markdownPath && attachments.length > 0
    ? parseResourceMarkdownSegments(content, markdownPath)
    : [];
  if (!segments.some((segment) => segment.kind !== "text")) {
    return { content, ...splitStashAttachments(content, attachments) };
  }
  let videoCount = 0;
  let fileCount = 0;
  for (const segment of segments) {
    if (segment.kind === "video") videoCount = Math.max(videoCount, segment.index);
    if (segment.kind === "file") fileCount = Math.max(fileCount, segment.index);
  }
  const imageCount = Math.max(0, attachments.length - videoCount - fileCount);
  const imagePaths = attachments.slice(0, imageCount);
  const videoPaths = attachments.slice(imageCount, imageCount + videoCount);
  const filePaths = attachments.slice(imageCount + videoCount);

  // 引用 → token：按段原始偏移回填，文本区段由切片承接。
  let output = "";
  let cursor = 0;
  let imageOrdinal = 0;
  for (const segment of segments) {
    if (segment.kind === "text") continue;
    output += content.slice(cursor, segment.start);
    if (segment.kind === "image") {
      imageOrdinal += 1;
      output += `[Image #${imageOrdinal}]`;
    } else if (segment.kind === "video") {
      output += `[Video #${segment.index}]`;
    } else {
      output += `[File #${segment.index}]`;
    }
    cursor = segment.end;
  }
  output += content.slice(cursor);
  return { content: output, imagePaths, videoPaths, filePaths };
}

// 截断记录的完整内容（非截断记录直接用 content，无缓存语义）。
async function getRecordFullContent(record: RecordPreviewInput): Promise<string> {
  if (!record.contentTruncated) return record.content;
  return invoke<string>("get_clipboard_record_content", { id: record.id });
}

/** 预览输入：RecordView 与原始记录均可直接满足（判定字段来自 domain）。 */
export interface RecordPreviewInput {
  id: string;
  recordType: ClipboardRecord["type"];
  content: string;
  contentTruncated: boolean;
  hasImages: boolean;
}

export async function loadRecordPreviewSegments(
  record: RecordPreviewInput,
): Promise<RadialPreviewSegment[]> {
  if (record.recordType === "image") {
    return [{ type: "image", path: record.content }];
  }

  // 文件记录：图片/视频/音频按媒体预览（径向菜单预览面板、资源详情页与
  // 主窗口展开预览共用此判定）；常见文本格式读取内容预览；其余格式回退
  // 为路径展示。
  if (record.recordType === "file") {
    const mediaKind = fileMediaKindFromPath(record.content);
    if (mediaKind) {
      return [{ type: mediaKind, path: record.content }];
    }
    if (TEXT_EXTENSIONS.has(getResourceExtension(record.content))) {
      try {
        const text = await invoke<string>("read_clipboard_text_preview", {
          id: record.id,
        });
        return [{ type: "text", content: text }];
      } catch {
        // 读取失败（文件已移动/删除等）时回退为路径展示。
      }
    }
    return [{ type: "text", content: record.content }];
  }

  const [content, attachments] = await Promise.all([
    getRecordFullContent(record),
    record.hasImages ? getStashImages(record.id) : Promise.resolve([]),
  ]);
  const { imagePaths, videoPaths, filePaths } = splitStashAttachments(content, attachments);
  return buildRadialPreviewSegments(content, imagePaths, videoPaths, filePaths);
}
