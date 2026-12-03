import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import {
  openResourceFile,
  readStashTextPreview,
  type ResourceTextPreview,
} from "../domain/mediaAssets";
import { getResourceFileName } from "../domain/fileName";
import { isTextPreviewableFile } from "../domain/mediaKind";
import { useResourceMediaSrc } from "../hooks/useResourceMediaSrc";
import { Icons } from "./Icons";
import { ResourceMediaPlayer } from "../pages/ResourcePage/ResourceMediaPlayer";

/** 媒体引用胶囊（MediaRefCapsule）的完整预览目标：胶囊点击时组装，
 * null 即不渲染。 */
export type MediaRefPreview =
  | { kind: "image"; path: string; alt?: string }
  | { kind: "video"; path: string; name?: string }
  | { kind: "file"; path: string; name?: string };

// 引用胶囊的完整预览灯箱（详情页/兜底段/径向预览共用）：容器与关闭钮
// 复用 .image-lightbox chrome，内容三族——图片原图（加载失败给不可用
// 占位）、视频（文件名条 + ResourceMediaPlayer，与新建窗口视频预览
// 同构）、文件（文本类读 1 MB 截断窗，其余元信息卡 + 系统应用打开）。
// Esc 为元素级 keydown stopPropagation（径向窗口的 document 层 Esc 会
// 关整窗，元素层拦截后灯箱独占本次 Esc），挂载即焦点承接键盘。

function LightboxImage({ path, alt }: { path: string; alt?: string }) {
  const { t } = useTranslation();
  const { src, failed } = useResourceMediaSrc(path);
  if (failed) {
    return (
      <div className="media-ref-preview-error" role="alert">
        {t("resources.mediaUnavailable")}
      </div>
    );
  }
  if (!src) return null;
  return (
    <img
      className="media-ref-preview-img"
      src={src}
      alt={alt ?? ""}
      draggable={false}
      onClick={(event) => event.stopPropagation()}
    />
  );
}

function LightboxFile({ path, name }: { path: string; name?: string }) {
  const { t } = useTranslation();
  const [text, setText] = useState<ResourceTextPreview | null>(null);
  const [failed, setFailed] = useState(false);
  const [openFailed, setOpenFailed] = useState(false);
  const readable = isTextPreviewableFile(path);

  // 文本类文件读后端截断预览（1 MB，UTF-8 边界收尾），非文本文件不取
  // 正文走元信息卡；目标切换即重置，卸载竞态用 cancelled 收口。
  useEffect(() => {
    setText(null);
    setFailed(false);
    if (!readable) return;
    let cancelled = false;
    readStashTextPreview(path)
      .then((preview) => {
        if (!cancelled) setText(preview);
      })
      .catch(() => {
        if (!cancelled) setFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [readable, path]);

  if (!readable) {
    return (
      <div
        className="media-ref-preview-file is-meta"
        onClick={(event) => event.stopPropagation()}
      >
        <span className="media-ref-preview-file-icon" aria-hidden="true">{Icons.file}</span>
        <span className="media-ref-preview-file-name">{name ?? getResourceFileName(path)}</span>
        <span className="media-ref-preview-file-path" title={path}>{path}</span>
        <button
          type="button"
          className="ui-btn"
          onClick={() => {
            setOpenFailed(false);
            openResourceFile(path).catch(() => setOpenFailed(true));
          }}
        >
          {t("resources.openWithSystemApp")}
        </button>
        {openFailed && (
          <span className="media-ref-preview-file-open-failed" role="alert">
            {t("resources.openInSystemAppFailed")}
          </span>
        )}
      </div>
    );
  }
  return (
    <div className="media-ref-preview-file" onClick={(event) => event.stopPropagation()}>
      <div className="media-ref-preview-file-head">
        <span className="media-ref-preview-file-name">{name ?? getResourceFileName(path)}</span>
        {text?.truncated && (
          <span className="media-ref-preview-file-truncated">
            {t("resources.previewTruncated")}
          </span>
        )}
      </div>
      {failed ? (
        <div className="media-ref-preview-file-error" role="alert">
          {t("resources.previewReadFailed")}
        </div>
      ) : text === null ? (
        <div className="media-ref-preview-file-loading">{t("common.loading")}</div>
      ) : (
        <pre className="media-ref-preview-file-text">{text.content}</pre>
      )}
    </div>
  );
}

export function MediaRefLightbox({
  preview,
  onClose,
}: {
  preview: MediaRefPreview | null;
  onClose: () => void;
}) {
  const { t } = useTranslation();
  const containerRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (preview) containerRef.current?.focus();
  }, [preview]);

  if (!preview) return null;
  const name = "name" in preview && preview.name
    ? preview.name
    : getResourceFileName(preview.path);

  // portal 挂 document.body：径向预览面板（预览动效/窗口缩放的 transform
  // 祖先）会把 position:fixed 困在 440px 条带里，遮罩铺不满窗口——脱离
  // 渲染树一劳永逸；React 合成事件仍沿组件树冒泡，面板级 stopPropagation
  // 与元素级 Esc 拦截语义不变。
  return createPortal(
    <div
      ref={containerRef}
      className="image-lightbox"
      role="dialog"
      aria-modal="true"
      aria-label={preview.kind === "image" ? preview.alt || name : name}
      tabIndex={-1}
      onClick={onClose}
      onKeyDown={(event) => {
        // 元素级拦截：径向窗口的 document 层 Esc 监听关整窗，灯箱开着时
        // Esc 必须只关灯箱（stopPropagation 阻断冒泡到 document）。
        if (event.key === "Escape") {
          event.stopPropagation();
          onClose();
        }
      }}
    >
      <button
        type="button"
        className="image-lightbox-close"
        onClick={(event) => {
          event.stopPropagation();
          onClose();
        }}
        aria-label={t("resources.closeImagePreview")}
        title={t("resources.closeImagePreview")}
      >
        ×
      </button>
      {preview.kind === "image" ? (
        <LightboxImage path={preview.path} alt={preview.alt} />
      ) : preview.kind === "video" ? (
        <div className="media-ref-preview-video" onClick={(event) => event.stopPropagation()}>
          {/* 标题行自带关闭叉（用户反馈屏角关闭钮不显眼）；吞掉点击防误关整层 */}
          <div className="media-ref-preview-video-head">
            <div className="media-ref-preview-video-name">{name}</div>
            <button
              type="button"
              className="media-ref-preview-video-close"
              aria-label={t("resources.closeImagePreview")}
              title={t("resources.closeImagePreview")}
              onClick={(event) => {
                event.stopPropagation();
                onClose();
              }}
            >
              ×
            </button>
          </div>
          <ResourceMediaPlayer kind="video" path={preview.path} />
        </div>
      ) : (
        <LightboxFile path={preview.path} name={preview.name} />
      )}
    </div>,
    document.body,
  );
}
