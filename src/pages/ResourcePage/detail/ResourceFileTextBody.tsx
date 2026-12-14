// 文件承载文本资源的只读正文体（ResourceDetailPage externalTextPath 分支）。
// 自 ResourceDetailPage.tsx 拆出（架构守卫规则 27 行数上限）。
// 纯文本：分块 + 块内标注分段渲染（原样迁移，行为零变化）；落盘 .md 含
// 图片/视频/附件引用（写端 render_resource_markdown 的 `![截图 N](rel)` /
// `[视频 N](rel)` / `[附件 N](rel)` 格式）时按 parseResourceMarkdownSegments
// 切段、groupResourceMarkdownFlow 组段为段落流——粘贴时 token 就在行内
// （无换行），胶囊必须内联跟随文本而不是逐个拆成独立块；媒体段渲染为与
// 新建窗口同族的引用胶囊（MediaRefCapsule，按出现顺序重编号），点击开
// 完整预览灯箱（MediaRefLightbox：原图/视频播放/文件文本窗）。text 行沿
// 用同一套标注偏移体系（data-chunk-start 携带原文全局偏移）。编辑态
// textarea 与保存链路不在此组件（md 原文往返编辑，引用语法自然保留）。

import { useMemo, useState } from "react";
import type { RefObject } from "react";
import { useTranslation } from "react-i18next";
import {
  groupResourceMarkdownFlow,
  parseResourceMarkdownSegments,
  singleMediaSegment,
  splitTextChunks,
} from "../../../domain/preview";
import {
  annotationsForChunk,
  buildAnnotatedSegments,
  type AnnotationKind,
  type ResourceAnnotation,
} from "../../../domain/annotations";
import { MediaRefCapsule } from "../../../components/MediaRefCapsule";
import { MediaRefLightbox, type MediaRefPreview } from "../../../components/MediaRefLightbox";
import { useResourceMediaSrc } from "../../../hooks/useResourceMediaSrc";
import { ResourceMediaPlayer } from "../../../components/ResourceMedia";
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

// 单媒体文档的图片直出（2026-11-22 用户定案「单张图片正常预览即可」）：
// 原图 inline 展示（原生尺寸封顶可视区），点击开灯箱；原图加载失败回退
// 为引用胶囊（与混排路径同族，不放开裂图）。
function SingleMediaImage({
  path,
  alt,
  onClick,
  fallback,
}: {
  path: string;
  alt?: string;
  onClick: () => void;
  fallback: React.ReactNode;
}) {
  const { src, failed } = useResourceMediaSrc(path);
  if (failed) return <>{fallback}</>;
  if (!src) return null;
  return (
    <img
      className="resource-detail-md-single-image"
      src={src}
      alt={alt ?? ""}
      draggable={false}
      onClick={onClick}
    />
  );
}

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
}) {
  const { t } = useTranslation();
  // 媒体胶囊的完整预览目标（MediaRefLightbox 自管原图解析/播放器/文本窗）。
  const [mediaPreview, setMediaPreview] = useState<MediaRefPreview | null>(null);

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

  // 混排路径：切段 → 段落流（token 无换行就同行内联，与粘贴时的排版
  // 一致）；行内 text run 沿用标注体系（buildAnnotatedSegments 以 run
  // 全文偏移为基），划选→全文偏移、标注定位/跳转链路与纯文本态完全同构
  // （useResourceAnnotations 按 data-chunk-start 祖先换算，对内联 span
  // 同样成立）。
  const flowLines = useMemo(
    () => groupResourceMarkdownFlow(markdownSegments),
    [markdownSegments],
  );

  // 单媒体文档（一张图/一段视频 + 无实质文本）：媒体本体直接预览，
  // 不渲染成一颗胶囊（2026-11-22 用户定案）。
  const singleMedia = useMemo(
    () =>
      singleMediaSegment(
        markdownSegments,
        (segment) => segment.kind,
        (segment) => (segment.kind === "text" ? segment.text : null),
      ),
    [markdownSegments],
  );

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
            className="ui-card-btn ui-card-btn-sm resource-text-external-open"
            onClick={onOpenExternal}
          >
            {t("resources.openInSystemApp")}
          </button>
        </div>
      )}
      <div className={`resource-detail-text-chunks${mixed ? " mixed" : ""}`}>
        {mixed
          ? (() => {
              // 单媒体直出：图片本体（失败回退胶囊）/视频播放器；文件与
              // 多段混排仍走段落流胶囊。
              if (singleMedia?.kind === "image") {
                return (
                  <SingleMediaImage
                    path={singleMedia.path}
                    alt={singleMedia.alt}
                    onClick={() =>
                      setMediaPreview({ kind: "image", path: singleMedia.path, alt: singleMedia.alt })
                    }
                    fallback={
                      <MediaRefCapsule
                        kind="image"
                        index={0}
                        path={singleMedia.path}
                        onOpen={() =>
                          setMediaPreview({ kind: "image", path: singleMedia.path, alt: singleMedia.alt })
                        }
                      />
                    }
                  />
                );
              }
              if (singleMedia?.kind === "video") {
                return (
                  <div className="resource-detail-md-single-media">
                    <ResourceMediaPlayer kind="video" path={singleMedia.path} />
                  </div>
                );
              }
              // 胶囊编号按出现顺序分族重计（与新建窗口「先出现者先编号」
              // 同语义；md 引用自带序号仅作写端依据，不直接采用）。
              let imageNo = 0;
              let videoNo = 0;
              let fileNo = 0;
              return flowLines.map((line, lineIndex) => {
                const chars = line.reduce(
                  (sum, item) => sum + (item.kind === "text" ? item.text.length : 0),
                  0,
                );
                return (
                  <div
                    className="resource-detail-md-line"
                    key={`line-${lineIndex}`}
                    style={{
                      containIntrinsicSize: `auto calc(${Math.max(1, Math.ceil(chars / CHUNK_CHARS_PER_LINE))} * 1.9em)`,
                    }}
                  >
                    {line.length === 0
                      ? // 空行（原文连续换行）以 <br> 保住行高节奏。
                        <br />
                      : line.map((item, itemIndex) => {
                          if (item.kind === "text") {
                            return (
                              <span
                                key={`t-${itemIndex}-${item.start}`}
                                className="resource-detail-md-run"
                                data-chunk-start={item.start}
                              >
                                {buildAnnotatedSegments(
                                  item.text,
                                  annotationsForChunk(annotations, item.start, item.text.length),
                                ).map((segment, segIndex) =>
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
                              </span>
                            );
                          }
                          if (item.kind === "image") {
                            return (
                              <MediaRefCapsule
                                key={`img-${itemIndex}-${item.path}`}
                                kind="image"
                                index={imageNo++}
                                path={item.path}
                                onOpen={() => setMediaPreview({ kind: "image", path: item.path, alt: item.alt })}
                              />
                            );
                          }
                          if (item.kind === "video") {
                            return (
                              <MediaRefCapsule
                                key={`video-${itemIndex}-${item.path}`}
                                kind="video"
                                index={videoNo++}
                                path={item.path}
                                onOpen={() => setMediaPreview({ kind: "video", path: item.path })}
                              />
                            );
                          }
                          return (
                            <MediaRefCapsule
                              key={`file-${itemIndex}-${item.path}`}
                              kind="file"
                              index={fileNo++}
                              path={item.path}
                              name={item.name}
                              onOpen={() => setMediaPreview({ kind: "file", path: item.path, name: item.name })}
                            />
                          );
                        })}
                  </div>
                );
              });
            })()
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
      <MediaRefLightbox preview={mediaPreview} onClose={() => setMediaPreview(null)} />
    </div>
  );
}
