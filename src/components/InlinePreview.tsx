import { getResourceFileThumbnail, readClipboardTextPreviewById, readQuickInputTextPreview, readResourceTextPreview, type ResourceTextPreview } from "../domain/mediaAssets";
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  groupResourceMarkdownFlow,
  parseResourceMarkdownSegments,
  singleMediaSegment,
  type ResourceMarkdownFlowItem,
} from "../domain/preview";
import { HighlightText } from "./HighlightText";
import { Icons } from "./Icons";
import { MediaRefCapsule } from "./MediaRefCapsule";
import { MediaRefLightbox, type MediaRefPreview } from "./MediaRefLightbox";
import { useInViewOnce } from "../hooks/useInViewOnce";
import { useResourceMediaSrc } from "../hooks/useResourceMediaSrc";

interface InlineImagePreviewProps {
  path: string;
  alt: string;
  className?: string;
  /** 文件版本（修改毫秒）：URL 随覆盖保存变化，绕开 WebView 旧缓存。 */
  version?: string;
}

export function InlineImagePreview({
  path,
  alt,
  className = "",
  version,
}: InlineImagePreviewProps) {
  const { t } = useTranslation();
  // 解析/加载失败统一收口在 useResourceMediaSrc（含 <img> onError 上报）。
  const { src, failed, reportFailed } = useResourceMediaSrc(path, version);

  if (failed) {
    return (
      <div className={`inline-preview-fallback ${className}`} role="img" aria-label={t("resources.mediaUnavailable")}>
        {Icons.image}
        <span>{t("resources.mediaUnavailable")}</span>
      </div>
    );
  }
  if (!src) return <div className={`inline-preview-loading ${className}`} aria-hidden="true" />;
  return (
    <img
      className={className}
      src={src}
      alt={alt}
      draggable={false}
      onError={reportFailed}
    />
  );
}

interface InlineTextFilePreviewProps {
  path?: string;
  recordId?: string;
  resourcePath?: string;
  resourceVersion?: string;
  /** .md 绝对路径（资源分支下即 resourcePath 本体）：内容含引用
   *  （`![截图 N](rel)` 等）时切段为段落流 + 引用胶囊（与详情页/新建
   *  窗口同族，卡片预览与点击进去的正文始终一致），无引用回退纯文本。 */
  markdownPath?: string;
  search?: string;
}

const resourceTextPreviewCache = new Map<string, ResourceTextPreview>();
const resourceTextPreviewRequests = new Map<string, Promise<ResourceTextPreview>>();

function loadResourceTextPreview(path: string, version?: string): Promise<ResourceTextPreview> {
  const cacheKey = `${path}\u0000${version ?? ""}`;
  const cached = resourceTextPreviewCache.get(cacheKey);
  if (cached !== undefined) return Promise.resolve(cached);

  const pending = resourceTextPreviewRequests.get(cacheKey);
  if (pending) return pending;

  const request = readResourceTextPreview(path)
    .then((preview) => {
      resourceTextPreviewCache.set(cacheKey, preview);
      return preview;
    })
    .finally(() => {
      resourceTextPreviewRequests.delete(cacheKey);
    });
  resourceTextPreviewRequests.set(cacheKey, request);
  return request;
}

export function InlineTextFilePreview({
  path,
  recordId,
  resourcePath,
  resourceVersion,
  markdownPath,
  search,
}: InlineTextFilePreviewProps) {
  const { t } = useTranslation();
  const [content, setContent] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    let cancelled = false;
    setContent(null);
    setFailed(false);
    const request = resourcePath
      ? loadResourceTextPreview(resourcePath, resourceVersion)
      : recordId
        ? readClipboardTextPreviewById(recordId)
        : readQuickInputTextPreview(path ?? "");
    request
      .then((preview) => {
        // 资源库路径返回 {content, truncated}，其余两条命令返回纯文本；
        // 卡片预览是局部视图，截断无需提示。
        const text = typeof preview === "string" ? preview : preview.content;
        if (!cancelled) setContent(text);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [path, recordId, resourcePath, resourceVersion]);

  // .md 引用切段（hooks 先于早退分支）：有媒体引用走段落流 + 胶囊，
  // 无引用回退纯文本 <pre>（零行为变化）。
  const mdSegments = useMemo(
    () => (markdownPath && content ? parseResourceMarkdownSegments(content, markdownPath) : []),
    [markdownPath, content],
  );
  const flowLines = useMemo(() => groupResourceMarkdownFlow(mdSegments), [mdSegments]);
  const hasRefs = mdSegments.some((segment) => segment.kind !== "text");
  // 单图 md 卡片：缩略直出（与图片卡同源缓存），不再渲染成一颗胶囊。
  const singleMedia = useMemo(
    () =>
      singleMediaSegment(
        mdSegments,
        (segment) => segment.kind,
        (segment) => (segment.kind === "text" ? segment.text : null),
      ),
    [mdSegments],
  );

  if (failed) {
    return (
      <div className="inline-preview-error" role="alert">
        {t("resources.previewError")}
      </div>
    );
  }
  if (content === null) {
    return <div className="inline-preview-loading" aria-label={t("common.loading")} />;
  }
  if (hasRefs) {
    if (singleMedia?.kind === "image") {
      return (
        <CardSingleImageThumb
          path={singleMedia.path}
          fallback={<InlineMarkdownFlow lines={flowLines} search={search} />}
        />
      );
    }
    return <InlineMarkdownFlow lines={flowLines} search={search} />;
  }
  return (
    <pre className="inline-text-file-preview">
      <HighlightText text={content} search={search} />
    </pre>
  );
}

// 单图 md 卡片的缩略直出（2026-11-22 用户定案「单张图片正常预览即可」）：
// 256 缩略图铺满卡片预览位（与图片卡同源缓存），取不到（解不了/加载
// 失败）回退段落流胶囊，不放裂图。取数经 useInViewOnce 门控——与图片卡
// 同款懒加载约定（content-visibility 只省绘制拦不住请求，整库列表不能
// 一进页就打一串缩略命令）。视频单媒体保持胶囊（封面帧已在胶囊缩略位）。
function CardSingleImageThumb({
  path,
  fallback,
}: {
  path: string;
  fallback: React.ReactNode;
}) {
  const [viewportRef, inView] = useInViewOnce<HTMLDivElement>();
  const [thumb, setThumb] = useState("");
  const [failed, setFailed] = useState(false);
  useEffect(() => {
    if (!inView) return;
    let cancelled = false;
    setFailed(false);
    getResourceFileThumbnail(path, 256)
      .then((base64) => {
        if (cancelled) return;
        // 缩略图命令恒回 JPEG（2026-12-05 传输编码，透明合成白底）。
  if (base64) setThumb(`data:image/jpeg;base64,${base64}`);
        else setFailed(true);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [inView, path]);
  if (failed) return <>{fallback}</>;
  return (
    <div className="inline-md-single-thumb-box" ref={viewportRef}>
      {thumb ? <img className="inline-md-single-thumb" src={thumb} alt="" draggable={false} /> : null}
    </div>
  );
}

// .md 引用内容的卡片流渲染：与详情页同构的段落流（token 无换行就同行
// 内联）+ 按出现顺序分族编号的引用胶囊；点击胶囊开完整预览灯箱（portal
// 挂 body，卡片悬停 transform 困不住）。搜索高亮按 text run 局部生效。
function InlineMarkdownFlow({
  lines,
  search,
}: {
  lines: ResourceMarkdownFlowItem[][];
  search?: string;
}) {
  const [mediaPreview, setMediaPreview] = useState<MediaRefPreview | null>(null);
  let imageNo = 0;
  let videoNo = 0;
  let fileNo = 0;
  return (
    <div className="inline-text-file-preview is-flow">
      {lines.map((line, lineIndex) => (
        <div className="inline-md-line" key={`line-${lineIndex}`}>
          {line.length === 0 ? (
            <br />
          ) : (
            line.map((item, itemIndex) => {
              if (item.kind === "text") {
                return (
                  <span className="inline-md-run" key={`t-${itemIndex}-${item.start}`}>
                    <HighlightText text={item.text} search={search} />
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
            })
          )}
        </div>
      ))}
      <MediaRefLightbox preview={mediaPreview} onClose={() => setMediaPreview(null)} />
    </div>
  );
}
