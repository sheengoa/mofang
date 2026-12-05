import { getResourceFileThumbnail } from "../../domain/mediaAssets";
import { mediaRatioKey, rememberMediaRatio } from "../../domain/mediaRatios";
import { useEffect, useRef, useState } from "react";
import { useInViewOnce } from "../../hooks/useInViewOnce";
import { useResourceMediaSrc } from "../../hooks/useResourceMediaSrc";
import { useTranslation } from "react-i18next";
import type { RadialPreviewSegment } from "../../domain/preview";
import { Icons } from "../../components/Icons";
import { MediaRefCapsule } from "../../components/MediaRefCapsule";
import { MediaRefLightbox, type MediaRefPreview } from "../../components/MediaRefLightbox";
import { VideoPoster, type VideoPosterProps } from "../../components/VideoPoster";
import { ResourceMediaPlayer, type ResourceMediaMetadata } from "./ResourceMediaPlayer";

export interface ResourceImageMetadata {
  width: number;
  height: number;
}

// 播放器已拆至 ResourceMediaPlayer.tsx（媒体胶囊灯箱 ↔ ResourceSegments
// 同文件互引断链）；转发出口保持既有 import 零改动。
export { ResourceMediaPlayer, type ResourceMediaMetadata };

// 文件图片缩略图的进程内缓存（LRU），列表卡片滚动时避免重复请求后端。
const fileThumbCache = new Map<string, string>();
const MAX_FILE_THUMBS = 240;

function rememberFileThumb(key: string, dataUrl: string) {
  fileThumbCache.delete(key);
  fileThumbCache.set(key, dataUrl);
  if (fileThumbCache.size > MAX_FILE_THUMBS) {
    const oldest = fileThumbCache.keys().next().value;
    if (oldest !== undefined) fileThumbCache.delete(oldest);
  }
}

/** 命中即刷新新近度：删了再写把键沉底，淘汰的才是真正最久未用的。 */
function touchFileThumb(key: string) {
  const cached = fileThumbCache.get(key);
  if (cached === undefined) return undefined;
  fileThumbCache.delete(key);
  fileThumbCache.set(key, cached);
  return cached;
}

/** 进程内缩略图缓存键：路径 + 文件版本，覆盖保存后自然失效取新。 */
function fileThumbCacheKey(path: string, version?: string) {
  return version ? `${path}\u0000${version}` : path;
}

/**
 * 列表卡片专用的文件图片缩略图：后端按"路径+大小+修改时间"解码缩放缓存，
 * 滚动时无需解码原图。后端解不了的格式（svg/heic 等）回退原图 ResourceImage。
 * 视觉为「原图虚影」：同图放大模糊铺底，前景完整展示，替代纯色留白。
 */
export function ResourceFileImage({
  path,
  alt,
  className = "",
  version,
}: {
  path: string;
  alt: string;
  className?: string;
  /** 文件版本（修改毫秒）：失效进程内缓存与后端缩放缓存。 */
  version?: string;
}) {
  const cacheKey = fileThumbCacheKey(path, version);
  const [src, setSrc] = useState(() => touchFileThumb(cacheKey) ?? "");
  const [failed, setFailed] = useState(false);
  // 真懒加载：进入视口（含 300px 预载边）才请求后端解码缩略图。
  // 挂载即请求会让大库一次触发成百上千个解码任务，滚动直接卡死；
  // content-visibility 只省绘制，拦不住 effect，必须在这里拦。
  const [viewportRef, inView] = useInViewOnce<HTMLDivElement>();

  useEffect(() => {
    const cachedUrl = touchFileThumb(cacheKey);
    if (cachedUrl) {
      setSrc(cachedUrl);
      setFailed(false);
      return;
    }
    if (!inView) return;
    let cancelled = false;
    setSrc("");
    setFailed(false);
    getResourceFileThumbnail(path, 256)
      .then((base64) => {
        if (cancelled) return;
        // 缩略图命令自 2026-12-05 恒回 JPEG（透明合成白底），载荷比 PNG 小 3~16 倍。
        const dataUrl = `data:image/jpeg;base64,${base64}`;
        rememberFileThumb(cacheKey, dataUrl);
        setSrc(dataUrl);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [cacheKey, inView, path]);

  if (failed) {
    return <ResourceImage path={path} alt={alt} className={className} version={version} />;
  }
  if (!src) {
    return (
      <div
        ref={viewportRef}
        className={`resource-media-loading ${className}`}
        aria-hidden="true"
      />
    );
  }
  return (
    <div className={`resource-thumb-blur ${className}`.trim()}>
      <img className="resource-thumb-blur-bg" src={src} alt="" aria-hidden="true" />
      <img
        className="resource-thumb-blur-fg"
        src={src}
        alt={alt}
        draggable={false}
        decoding="async"
        onLoad={(event) => {
          // 缩略图等比缩放，natural 宽高即素材原始比例（原生比例预览数据源）。
          rememberMediaRatio(
            mediaRatioKey(path, version),
            event.currentTarget.naturalWidth,
            event.currentTarget.naturalHeight,
          );
        }}
      />
    </div>
  );
}

export function ResourceImage({
  path,
  alt,
  className = "",
  onMetadata,
  version,
}: {
  path: string;
  alt: string;
  className?: string;
  onMetadata?: (meta: ResourceImageMetadata) => void;
  /** 文件版本（修改毫秒）：URL 随覆盖保存变化，绕开 WebView 旧缓存。 */
  version?: string;
}) {
  const { t } = useTranslation();
  const { src, failed } = useResourceMediaSrc(path, version);
  const [imageFailed, setImageFailed] = useState(false);
  const reportedSizeRef = useRef("");

  useEffect(() => {
    setImageFailed(false);
    reportedSizeRef.current = "";
  }, [src]);

  if (failed || imageFailed) {
    return (
      <div className={`resource-media-fallback ${className}`} role="img" aria-label={t("resources.mediaUnavailable")}>
        {Icons.image}
        <span>{t("resources.mediaUnavailable")}</span>
      </div>
    );
  }
  if (!src) return <div className={`resource-media-loading ${className}`} aria-hidden="true" />;
  return (
    <img
      className={className}
      src={src}
      alt={alt}
      draggable={false}
      loading="lazy"
      decoding="async"
      onLoad={(event) => {
        const image = event.currentTarget;
        if (image.naturalWidth <= 0 || image.naturalHeight <= 0) return;
        // 原图分支同样上报比例（缩略图解不了的 svg/heic 等格式的兜底数据源）。
        rememberMediaRatio(
          mediaRatioKey(path, version),
          image.naturalWidth,
          image.naturalHeight,
        );
        const sizeKey = `${image.naturalWidth}x${image.naturalHeight}`;
        if (reportedSizeRef.current === sizeKey) return;
        reportedSizeRef.current = sizeKey;
        onMetadata?.({ width: image.naturalWidth, height: image.naturalHeight });
      }}
      onError={() => setImageFailed(true)}
    />
  );
}

/**
 * 详情页原图干净展示：中性舞台上 contain 完整呈现原图，不做模糊虚影
 * 铺底——那是列表缩略图卡片的视觉，放进详情页会让整图看起来发糊。
 * className 施加于图片，高度约束由使用方 CSS 给定（如详情页的 62vh）。
 * onZoom 提供时图片可点击，回调携带已解析的图片 URL 供全屏灯箱使用。
 */
export function ResourceImageOriginal({
  path,
  alt,
  className = "",
  onMetadata,
  onZoom,
  version,
}: {
  path: string;
  alt: string;
  className?: string;
  onMetadata?: (meta: ResourceImageMetadata) => void;
  onZoom?: (src: string) => void;
  version?: string;
}) {
  const { src, failed } = useResourceMediaSrc(path, version);
  const [imageFailed, setImageFailed] = useState(false);
  const reportedSizeRef = useRef("");

  useEffect(() => {
    setImageFailed(false);
    reportedSizeRef.current = "";
  }, [src]);

  if (failed || imageFailed) {
    return (
      <div className={`resource-media-fallback ${className}`} role="img" aria-label={alt}>
        {Icons.image}
        <span>{alt}</span>
      </div>
    );
  }
  if (!src) return <div className={`resource-media-loading ${className}`} aria-hidden="true" />;
  return (
    <img
      className={className}
      src={src}
      alt={alt}
      draggable={false}
      decoding="async"
      onClick={onZoom
        ? (event) => {
            // 阻止冒泡，避免触发外层容器的点击行为。
            event.stopPropagation();
            onZoom(src);
          }
        : undefined}
      onLoad={(event) => {
        const image = event.currentTarget;
        if (image.naturalWidth <= 0 || image.naturalHeight <= 0) return;
        // 原图分支同样上报比例（缩略图解不了的 svg/heic 等格式的兜底数据源）。
        rememberMediaRatio(
          mediaRatioKey(path, version),
          image.naturalWidth,
          image.naturalHeight,
        );
        const sizeKey = `${image.naturalWidth}x${image.naturalHeight}`;
        if (reportedSizeRef.current === sizeKey) return;
        reportedSizeRef.current = sizeKey;
        onMetadata?.({ width: image.naturalWidth, height: image.naturalHeight });
      }}
      onError={() => setImageFailed(true)}
    />
  );
}

export function ResourceSegments({
  segments,
  compact = false,
}: {
  segments: RadialPreviewSegment[];
  compact?: boolean;
}) {
  // 媒体段胶囊化（与新建窗口/详情页 .md 同族）：点击开完整预览灯箱；
  // 编号按出现顺序分族重计。audio 无胶囊先例，维持内联音频条。
  const [mediaPreview, setMediaPreview] = useState<MediaRefPreview | null>(null);
  let imageNo = 0;
  let videoNo = 0;
  let fileNo = 0;
  return (
    <div className={`resource-segments${compact ? " compact" : ""}`}>
      {segments.map((segment, index) =>
        segment.type === "text" ? (
          <pre className="resource-segment-text" key={`text-${index}`}>
            {segment.content}
          </pre>
        ) : segment.type === "file" ? (
          <MediaRefCapsule
            kind="file"
            index={fileNo++}
            path={segment.path}
            name={segment.name}
            key={`file-${index}-${segment.path}`}
            onOpen={() => setMediaPreview({ kind: "file", path: segment.path, name: segment.name })}
          />
        ) : segment.type === "video" ? (
          <MediaRefCapsule
            kind="video"
            index={videoNo++}
            path={segment.path}
            version={segment.version}
            key={`video-${index}-${segment.path}-${segment.version ?? ""}`}
            onOpen={() => setMediaPreview({ kind: "video", path: segment.path })}
          />
        ) : segment.type === "image" ? (
          <MediaRefCapsule
            kind="image"
            index={imageNo++}
            path={segment.path}
            version={segment.version}
            key={`image-${index}-${segment.path}-${segment.version ?? ""}`}
            onOpen={() => setMediaPreview({ kind: "image", path: segment.path })}
          />
        ) : (
          <ResourceMediaPlayer
            key={`media-${index}-${segment.path}-${segment.version ?? ""}`}
            kind={segment.type}
            path={segment.path}
            version={segment.version}
          />
        ),
      )}
      <MediaRefLightbox preview={mediaPreview} onClose={() => setMediaPreview(null)} />
    </div>
  );
}

/**
 * 列表卡片专用的视频封面帧：统一实现见 components/VideoPoster.tsx，
 * 这里保留原函数名作为资源卡片的转发出口（占位图标用资源卡视觉）。
 */
export function ResourceVideoPoster(
  props: Omit<VideoPosterProps, "iconClassName">,
) {
  return <VideoPoster iconClassName="resource-card-visual-icon" {...props} />;
}
