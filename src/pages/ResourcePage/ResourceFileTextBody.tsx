// 文件承载文本资源的只读正文体（ResourceDetailPage externalTextPath 分支）。
// 自 ResourceDetailPage.tsx 拆出（架构守卫规则 27 行数上限）。
// 纯文本：分块 + 块内标注分段渲染（原样迁移，行为零变化）；落盘 .md 含
// 图片/附件引用（写端 render_resource_markdown 的 `![截图 N](rel)` /
// `[附件 N](rel)` 格式）时按 parseResourceMarkdownSegments 切段做图文
// 混排——text 段沿用同一套标注偏移体系（块携带原文全局偏移），image 段
// 走 media server 原图 + onZoom 灯箱，file 段文件名条。编辑态 textarea
// 与保存链路不在此组件（md 原文往返编辑，图片引用语法自然保留）。

import { useMemo } from "react";
import type { RefObject } from "react";
import { useTranslation } from "react-i18next";
import {
  parseResourceMarkdownSegments,
  splitTextChunks,
} from "../../domain/preview";
import {
  annotationsForChunk,
  buildAnnotatedSegments,
  type AnnotationKind,
  type ResourceAnnotation,
} from "../../domain/annotations";
import { fileMediaKindFromPath } from "../../domain/mediaKind";
import { Icons } from "../../components/Icons";
import { ImageLightbox } from "../../components/ImageLightbox";
import { ResourceFileImage, ResourceImageOriginal, ResourceMediaPlayer } from "./ResourceMedia";
import { ANN_ICONS } from "./annotationIcons";

// content-visibility 跳渲染时的高度估算：每行约 72 个全半角混合字符，
// 行高由 CSS 1.9em 承担（与 ResourceDetailPage 版本预览分支同款公式）。
const CHUNK_CHARS_PER_LINE = 72;

const ANN_HL_KINDS: { kind: AnnotationKind; tipKey: string; swatchClass: string }[] = [
  { kind: "hl-y", tipKey: "resources.annHlY", swatchClass: "tb-swatch-y" },
  { kind: "hl-g", tipKey: "resources.annHlG", swatchClass: "tb-swatch-g" },
  { kind: "hl-b", tipKey: "resources.annHlB", swatchClass: "tb-swatch-b" },
  { kind: "hl-o", tipKey: "resources.annHlO", swatchClass: "tb-swatch-o" },
  { kind: "hl-p", tipKey: "resources.annHlP", swatchClass: "tb-swatch-p" },
];

interface AnnotatedChunk {
  start: number;
  chars: number;
  segments: ReturnType<typeof buildAnnotatedSegments>;
}

type MixedBlock =
  | { kind: "text"; chunks: AnnotatedChunk[] }
  | { kind: "image"; path: string; alt: string }
  | { kind: "video"; path: string; index: number }
  | { kind: "file"; name: string; path: string; index: number };

const renderAnnotatedChunk = (chunk: AnnotatedChunk, key: number) => (
  <pre
    key={key}
    className="resource-detail-text-chunk"
    data-chunk-start={chunk.start}
    style={{
      containIntrinsicSize: `auto calc(${Math.ceil(chunk.chars / CHUNK_CHARS_PER_LINE)} * 1.9em)`,
    }}
  >
    {chunk.segments.map((segment, segIndex) =>
      segment.kinds.length ? (
        <span
          key={segIndex}
          className={`ann ${segment.kinds.join(" ")}`}
          data-ann={segment.annId}
        >
          {segment.text}
        </span>
      ) : (
        segment.text
      ),
    )}
  </pre>
);

export function ResourceFileTextBody({
  content,
  markdownPath,
  truncated,
  openExternalFailed,
  onOpenExternal,
  contentEditing,
  annotations,
  annSelection,
  toolbarRef,
  annFeedback,
  applyAnnotation,
  clearAnnotationsInRange,
  copySelectedText,
  onImageZoom,
  lightboxSrc,
  onLightboxClose,
  imageAlt,
}: {
  content: string;
  /** .md 绝对路径：图片/附件相对引用的解析基准（所在目录）。 */
  markdownPath?: string;
  truncated: boolean;
  openExternalFailed: boolean;
  onOpenExternal: () => void;
  contentEditing: boolean;
  annotations: ResourceAnnotation[];
  annSelection: { start: number; end: number; text: string } | null;
  toolbarRef: RefObject<HTMLDivElement | null>;
  annFeedback: string | null;
  applyAnnotation: (kind: AnnotationKind) => void;
  clearAnnotationsInRange: () => void;
  copySelectedText: () => void;
  onImageZoom: (src: string) => void;
  lightboxSrc: string | null;
  onLightboxClose: () => void;
  imageAlt: string;
}) {
  const { t } = useTranslation();

  // 引用切段：无引用 → 空数组 → 纯文本渲染路径（零行为变化）。
  const markdownSegments = useMemo(
    () => parseResourceMarkdownSegments(content, markdownPath),
    [content, markdownPath],
  );
  const mixed = markdownSegments.length > 0;

  // 纯文本路径：全文分块 + 块内标注分段（原 useResourceAnnotations 的
  // annotatedChunks 逻辑移入——混排路径按段原始偏移另行计算）。
  const plainChunks = useMemo(() => {
    const result: AnnotatedChunk[] = [];
    let offset = 0;
    for (const chunk of splitTextChunks(content)) {
      result.push({
        start: offset,
        chars: chunk.length,
        segments: buildAnnotatedSegments(
          chunk,
          annotationsForChunk(annotations, offset, chunk.length),
        ),
      });
      offset += chunk.length;
    }
    return result;
  }, [content, annotations]);

  // 混排路径：text 段按原始偏移再分块（超长段走同一 content-visibility
  // 粒度），标注偏移以段原始 start 为基换算到块内——划选→全文偏移、
  // 标注定位/跳转链路与纯文本态完全同构。
  const mixedBlocks = useMemo<MixedBlock[]>(() => {
    if (markdownSegments.length === 0) return [];
    return markdownSegments.map((segment) => {
      if (segment.kind === "image") {
        return { kind: "image", path: segment.path, alt: segment.alt };
      }
      if (segment.kind === "file") {
        return { kind: "file", name: segment.name, path: segment.path, index: segment.index };
      }
      if (segment.kind === "video") {
        return { kind: "video", path: segment.path, index: segment.index };
      }
      const chunks: AnnotatedChunk[] = [];
      let offset = segment.start;
      for (const text of splitTextChunks(segment.text)) {
        chunks.push({
          start: offset,
          chars: text.length,
          segments: buildAnnotatedSegments(
            text,
            annotationsForChunk(annotations, offset, text.length),
          ),
        });
        offset += text.length;
      }
      return { kind: "text", chunks };
    });
  }, [markdownSegments, annotations]);

  return (
    <div className="resource-detail-text-body">
      {truncated && (
        <div className="resource-detail-truncated-hint" role="note">
          <span>{t("resources.textTruncatedHint")}</span>
          {openExternalFailed && (
            <span className="resource-text-external-failed" role="alert">
              {t("resources.openInSystemAppFailed")}
            </span>
          )}
          <button
            type="button"
            className="resource-secondary-button resource-text-external-open"
            onClick={onOpenExternal}
          >
            {t("resources.openInSystemApp")}
          </button>
        </div>
      )}
      <div className={`resource-detail-text-chunks${mixed ? " mixed" : ""}`}>
        {mixed
          ? mixedBlocks.map((block, index) =>
              block.kind === "text" ? (
                block.chunks.map((chunk, chunkIndex) => renderAnnotatedChunk(chunk, chunkIndex))
              ) : block.kind === "image" ? (
                <figure className="resource-detail-md-figure" key={`img-${index}-${block.path}`}>
                  <ResourceImageOriginal
                    path={block.path}
                    alt={block.alt}
                    className="resource-detail-md-image"
                    onZoom={onImageZoom}
                  />
                </figure>
              ) : block.kind === "video" ? (
                // 视频引用：内嵌播放器（media server 直流），与图片块同节奏。
                <figure className="resource-detail-md-figure" key={`video-${index}-${block.path}`}>
                  <ResourceMediaPlayer kind="video" path={block.path} />
                </figure>
              ) : (
                // 附件引用胶囊：图标/缩略 + 引用自带序号（原名收进 tooltip，
                // 与编辑器标记的编号语义对齐——用户定案不加文件名）。
                <div
                  className="resource-detail-md-file"
                  key={`file-${index}-${block.path}`}
                  title={`${block.name} · ${block.path}`}
                >
                  {fileMediaKindFromPath(block.path) === "image" ? (
                    <ResourceFileImage path={block.path} alt="" className="resource-detail-md-file-thumb" />
                  ) : (
                    <span className="resource-detail-md-file-icon">{Icons.file}</span>
                  )}
                  <span>{t("resources.mdAttachment", { index: block.index })}</span>
                </div>
              ),
            )
          : plainChunks.map((chunk, index) => renderAnnotatedChunk(chunk, index))}
      </div>
      {annSelection && !contentEditing && (
        <div
          ref={toolbarRef}
          className="annotation-toolbar"
          role="toolbar"
          aria-label={t("resources.annToolbarLabel")}
        >
          {ANN_HL_KINDS.map((entry) => (
            <button
              key={entry.kind}
              type="button"
              className="tb-btn"
              data-tip={t(entry.tipKey)}
              onMouseDown={(event) => event.preventDefault()}
              onClick={() => applyAnnotation(entry.kind)}
            >
              <span className={`tb-swatch ${entry.swatchClass}`} />
            </button>
          ))}
          <span className="tb-divider" />
          <button
            type="button"
            className="tb-btn"
            data-tip={t("resources.annBold")}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => applyAnnotation("bold")}
          >
            {ANN_ICONS.bold}
          </button>
          <button
            type="button"
            className="tb-btn"
            data-tip={t("resources.annUnderline")}
            onMouseDown={(event) => event.preventDefault()}
            onClick={() => applyAnnotation("underline")}
          >
            {ANN_ICONS.underline}
          </button>
          <span className="tb-divider" />
          <button
            type="button"
            className="tb-btn"
            data-tip={t("resources.annCopy")}
            onMouseDown={(event) => event.preventDefault()}
            onClick={copySelectedText}
          >
            {ANN_ICONS.copy}
          </button>
          {annotations.some(
            (a) => a.start < annSelection.end && a.start + a.length > annSelection.start,
          ) && (
            <button
              type="button"
              className="tb-btn danger"
              data-tip={t("resources.annClear")}
              onMouseDown={(event) => event.preventDefault()}
              onClick={clearAnnotationsInRange}
            >
              {ANN_ICONS.eraser}
            </button>
          )}
        </div>
      )}
      {annFeedback && (
        <div className="annotation-toast" role="status">{annFeedback}</div>
      )}
      {lightboxSrc && (
        <ImageLightbox
          src={lightboxSrc}
          alt={imageAlt}
          onClose={onLightboxClose}
        />
      )}
    </div>
  );
}
