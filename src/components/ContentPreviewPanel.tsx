import { useState } from "react";
import { useTranslation } from "react-i18next";
import type { RadialPreviewSegment } from "../domain/preview";
import { MediaRefCapsule } from "./MediaRefCapsule";
import { MediaRefLightbox, type MediaRefPreview } from "./MediaRefLightbox";
import { ResourceMediaPlayer } from "../pages/ResourcePage/ResourceMedia";
import { Icons } from "./Icons";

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
  // 媒体段胶囊化（与新建窗口/详情页同族）：点击开完整预览灯箱（灯箱
  // 覆盖层铺满径向窗口，Esc 为元素级拦截不会连带关整窗）。编号按出现
  // 顺序分族重计；audio 无胶囊先例，维持内联音频条。
  const [mediaPreview, setMediaPreview] = useState<MediaRefPreview | null>(null);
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
        ) : (
          segments.map((segment, index) => segment.type === "text" ? (
            <div className="content-preview-text" key={`text-${index}`}>
              {segment.content}
            </div>
          ) : segment.type === "file" ? (
            <div className="content-preview-ref" key={`file-${index}-${segment.path}`}>
              <MediaRefCapsule
                kind="file"
                index={fileNo++}
                path={segment.path}
                name={segment.name}
                onOpen={() => setMediaPreview({ kind: "file", path: segment.path, name: segment.name })}
              />
            </div>
          ) : segment.type === "video" ? (
            <div className="content-preview-ref" key={`video-${index}-${segment.path}-${segment.version ?? ""}`}>
              <MediaRefCapsule
                kind="video"
                index={videoNo++}
                path={segment.path}
                version={segment.version}
                onOpen={() => setMediaPreview({ kind: "video", path: segment.path })}
              />
            </div>
          ) : segment.type === "image" ? (
            <div className="content-preview-ref" key={`image-${index}-${segment.path}-${segment.version ?? ""}`}>
              <MediaRefCapsule
                kind="image"
                index={imageNo++}
                path={segment.path}
                version={segment.version}
                onOpen={() => setMediaPreview({ kind: "image", path: segment.path })}
              />
            </div>
          ) : (
            <ResourceMediaPlayer
              kind={segment.type}
              path={segment.path}
              version={segment.version}
              key={`media-${index}-${segment.path}-${segment.version ?? ""}`}
            />
          ))
        )}
      </div>
      <MediaRefLightbox preview={mediaPreview} onClose={() => setMediaPreview(null)} />
    </section>
  );
}
