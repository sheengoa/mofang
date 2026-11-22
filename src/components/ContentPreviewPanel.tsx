import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  groupRadialPreviewFlowLines,
  singleMediaSegment,
  type RadialPreviewSegment,
} from "../domain/preview";
import { MediaRefCapsule } from "./MediaRefCapsule";
import { MediaRefLightbox, type MediaRefPreview } from "./MediaRefLightbox";
import { ResourceMediaPlayer } from "../pages/ResourcePage/ResourceMedia";
import { useResourceMediaSrc } from "../hooks/useResourceMediaSrc";
import { Icons } from "./Icons";

// 单媒体文档的图片直出（2026-11-22 用户定案「单张图片正常预览即可」）：
// 原图 inline 展示，点击开灯箱；加载失败回退为引用胶囊。
function PanelSingleImage({
  path,
  version,
  onOpen,
  fallback,
}: {
  path: string;
  version?: string;
  onOpen: () => void;
  fallback: React.ReactNode;
}) {
  const { src, failed } = useResourceMediaSrc(path, version);
  if (failed) return <>{fallback}</>;
  if (!src) return null;
  return (
    <img
      className="content-preview-media-img"
      src={src}
      alt=""
      draggable={false}
      onClick={(event) => {
        event.stopPropagation();
        onOpen();
      }}
    />
  );
}

interface ContentPreviewPanelProps {
  segments: RadialPreviewSegment[] | null;
  className: string;
  onClick?: (event: React.MouseEvent<HTMLElement>) => void;
  onMouseLeave?: (event: React.MouseEvent<HTMLElement>) => void;
  onClose?: () => void;
}

export function ContentPreviewPanel({
  segments,
  className,
  onClick,
  onMouseLeave,
  onClose,
}: ContentPreviewPanelProps) {
  const { t } = useTranslation();
  // 媒体段胶囊化 + 段落流（与详情页/新建窗口同族同排布）：text 按换行
  // 拆行、媒体胶囊内联到原行位置（groupRadialPreviewFlowLines），不再
  // 一段一行。点击胶囊开完整预览灯箱（覆盖层铺满径向窗口，Esc 为元素级
  // 拦截不会连带关整窗）。编号按出现顺序分族重计；audio 无胶囊先例，
  // 维持内联音频条（行内 inline-flex）。
  const [mediaPreview, setMediaPreview] = useState<MediaRefPreview | null>(null);
  const flowLines = useMemo(
    () => groupRadialPreviewFlowLines(segments ?? []),
    [segments],
  );
  // 单媒体文档（一张图/一段视频 + 无实质文本）：媒体本体直接预览。
  const singleMedia = useMemo(
    () =>
      singleMediaSegment(
        segments ?? [],
        (segment) => segment.type,
        (segment) => (segment.type === "text" ? segment.content : null),
      ),
    [segments],
  );
  // 编号按行流出现顺序分族重计（渲染即递增，与旧逐段渲染同语义）。
  let imageNo = 0;
  let videoNo = 0;
  let fileNo = 0;

  return (
    <section
      className={`content-preview-panel ${className}`}
      aria-label={t("radialMenu.previewTitle")}
      data-content-preview
      onClick={onClick}
      onMouseLeave={onMouseLeave}
    >
      <div className="content-preview-header">
        <div className="content-preview-title">{t("radialMenu.previewTitle")}</div>
        {onClose && (
          <button
            className="content-preview-close"
            type="button"
            aria-label={t("radialMenu.closePreview")}
            title={t("radialMenu.closePreview")}
            onClick={(event) => {
              event.preventDefault();
              event.stopPropagation();
              onClose();
            }}
          >
            {Icons.close}
          </button>
        )}
      </div>
      <div className="content-preview-body" data-content-preview-scroll>
        {segments === null ? (
          <div className="content-preview-loading">{t("common.loading")}</div>
        ) : singleMedia &&
          (singleMedia.type === "image" || singleMedia.type === "video" || singleMedia.type === "audio") ? (
          singleMedia.type === "image" ? (
            <PanelSingleImage
              path={singleMedia.path}
              version={singleMedia.version}
              onOpen={() => setMediaPreview({ kind: "image", path: singleMedia.path })}
              fallback={
                <MediaRefCapsule
                  kind="image"
                  index={0}
                  path={singleMedia.path}
                  version={singleMedia.version}
                  onOpen={() => setMediaPreview({ kind: "image", path: singleMedia.path })}
                />
              }
            />
          ) : (
            <div className="content-preview-media">
              <ResourceMediaPlayer
                kind={singleMedia.type}
                path={singleMedia.path}
                version={singleMedia.version}
              />
            </div>
          )
        ) : (
          flowLines.map((line, lineIndex) => (
            <div className="content-preview-line" key={`line-${lineIndex}`}>
              {line.length === 0 ? (
                <br />
              ) : (
                line.map((segment, itemIndex) => {
                  const key = `line-${lineIndex}-${itemIndex}`;
                  if (segment.type === "text") {
                    return (
                      <span className="content-preview-text-run" key={key}>
                        {segment.content}
                      </span>
                    );
                  }
                  if (segment.type === "file") {
                    return (
                      <span className="content-preview-ref" key={key}>
                        <MediaRefCapsule
                          kind="file"
                          index={fileNo++}
                          path={segment.path}
                          name={segment.name}
                          onOpen={() => setMediaPreview({ kind: "file", path: segment.path, name: segment.name })}
                        />
                      </span>
                    );
                  }
                  if (segment.type === "video") {
                    return (
                      <span className="content-preview-ref" key={key}>
                        <MediaRefCapsule
                          kind="video"
                          index={videoNo++}
                          path={segment.path}
                          version={segment.version}
                          onOpen={() => setMediaPreview({ kind: "video", path: segment.path })}
                        />
                      </span>
                    );
                  }
                  if (segment.type === "image") {
                    return (
                      <span className="content-preview-ref" key={key}>
                        <MediaRefCapsule
                          kind="image"
                          index={imageNo++}
                          path={segment.path}
                          version={segment.version}
                          onOpen={() => setMediaPreview({ kind: "image", path: segment.path })}
                        />
                      </span>
                    );
                  }
                  return (
                    <div className="content-preview-audio" key={key}>
                      <ResourceMediaPlayer
                        kind={segment.type}
                        path={segment.path}
                        version={segment.version}
                      />
                    </div>
                  );
                })
              )}
            </div>
          ))
        )}
      </div>
      <MediaRefLightbox preview={mediaPreview} onClose={() => setMediaPreview(null)} />
    </section>
  );
}
