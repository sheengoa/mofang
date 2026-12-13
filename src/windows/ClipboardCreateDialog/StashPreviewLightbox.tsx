// 新建内容编辑器的标记预览灯箱（自 StashEditor 拆出）：图片标记弹位图
// 灯箱、视频标记弹可播放预览、文件标记弹文本预览（文本类读后端截断预
// 览）或元信息卡（非文本类）。显示哪个灯箱由父组件在点击标记时设置；
// 打开即聚焦、文件正文加载与失败态、关闭回调都收在这里——父组件的
// onClose 负责清灯箱态并把光标还原回编辑器原位。
import { useEffect, useRef, useState } from "react";
import { openResourceFile, readStashTextPreview, type ResourceTextPreview } from "../../domain/mediaAssets";
import { isTextPreviewableFile } from "../../domain/mediaKind";
import { Icons } from "../../components/Icons";
import { ResourceMediaPlayer } from "../../components/ResourceMedia";
import type { StashFile, StashFilePreviewLabels, StashImage, StashVideo } from "./StashEditorModel";

interface Props {
  previewImage: StashImage | null;
  previewVideo: StashVideo | null;
  previewFile: StashFile | null;
  previewAlt: string;
  closePreviewLabel: string;
  filePreviewLabels: StashFilePreviewLabels;
  onClose: () => void;
}

export default function StashPreviewLightbox({
  previewImage,
  previewVideo,
  previewFile,
  previewAlt,
  closePreviewLabel,
  filePreviewLabels,
  onClose,
}: Props) {
  const previewRef = useRef<HTMLDivElement>(null);
  const [filePreviewText, setFilePreviewText] = useState<ResourceTextPreview | null>(null);
  const [filePreviewFailed, setFilePreviewFailed] = useState(false);

  useEffect(() => {
    if (previewImage || previewVideo || previewFile) previewRef.current?.focus();
  }, [previewImage, previewVideo, previewFile]);

  // 文件灯箱的文本预览：文本类文件读后端截断预览（1 MB，UTF-8 边界收尾），
  // 非文本文件不取正文、走元信息卡。目标文件切换即重置，卸载竞态用
  // cancelled 收口。
  useEffect(() => {
    setFilePreviewText(null);
    setFilePreviewFailed(false);
    if (!previewFile || !isTextPreviewableFile(previewFile.sourcePath)) return;
    let cancelled = false;
    readStashTextPreview(previewFile.sourcePath)
      .then((preview) => {
        if (!cancelled) setFilePreviewText(preview);
      })
      .catch(() => {
        if (!cancelled) setFilePreviewFailed(true);
      });
    return () => {
      cancelled = true;
    };
  }, [previewFile]);

  if (!previewImage && !previewVideo && !previewFile) return null;
  return (
    <>
      {previewImage ? (
        <div
          ref={previewRef}
          className="image-lightbox"
          role="dialog"
          aria-modal="true"
          aria-label={previewAlt}
          tabIndex={-1}
          onClick={onClose}
          onKeyDown={(event) => {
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
            aria-label={closePreviewLabel}
          >
            ×
          </button>
          <img
            className="clipboard-create-preview-img"
            src={previewImage.dataUrl}
            alt={previewAlt}
            onClick={(event) => event.stopPropagation()}
          />
        </div>
      ) : previewVideo ? (
        <div
          ref={previewRef}
          className="image-lightbox"
          role="dialog"
          aria-modal="true"
          aria-label={previewVideo.name}
          tabIndex={-1}
          onClick={onClose}
          onKeyDown={(event) => {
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
            aria-label={closePreviewLabel}
          >
            ×
          </button>
          <div
            className="clipboard-create-video-preview"
            onClick={(event) => event.stopPropagation()}
          >
            <div className="clipboard-create-video-preview-name">{previewVideo.name}</div>
            <ResourceMediaPlayer
              kind="video"
              path={previewVideo.sourcePath}
            />
          </div>
        </div>
      ) : previewFile ? (
        <div
          ref={previewRef}
          className="image-lightbox"
          role="dialog"
          aria-modal="true"
          aria-label={filePreviewLabels.alt}
          tabIndex={-1}
          onClick={onClose}
          onKeyDown={(event) => {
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
            aria-label={closePreviewLabel}
          >
            ×
          </button>
          {isTextPreviewableFile(previewFile.sourcePath) ? (
            <div
              className="clipboard-create-file-preview"
              onClick={(event) => event.stopPropagation()}
            >
              <div className="clipboard-create-file-preview-head">
                <span className="clipboard-create-file-preview-name">{previewFile.name}</span>
                {filePreviewText?.truncated && (
                  <span className="clipboard-create-file-preview-truncated">
                    {filePreviewLabels.truncated}
                  </span>
                )}
              </div>
              {filePreviewFailed ? (
                <div className="clipboard-create-file-preview-error" role="alert">
                  {filePreviewLabels.readError}
                </div>
              ) : filePreviewText === null ? (
                <div className="clipboard-create-file-preview-loading">
                  {filePreviewLabels.loading}
                </div>
              ) : (
                <pre className="clipboard-create-file-preview-text">{filePreviewText.content}</pre>
              )}
            </div>
          ) : (
            <div
              className="clipboard-create-file-preview is-meta"
              onClick={(event) => event.stopPropagation()}
            >
              <span className="clipboard-create-file-preview-icon" aria-hidden="true">
                {Icons.file}
              </span>
              <span className="clipboard-create-file-preview-name">{previewFile.name}</span>
              <span className="clipboard-create-file-preview-path" title={previewFile.sourcePath}>
                {previewFile.sourcePath}
              </span>
              <button
                type="button"
                className="ui-btn"
                onClick={() => {
                  void openResourceFile(previewFile.sourcePath).catch((e) =>
                    console.error("系统应用打开失败:", e),
                  );
                }}
              >
                {filePreviewLabels.open}
              </button>
            </div>
          )}
        </div>
      ) : null}
    </>
  );
}
