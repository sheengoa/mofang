import { useEffect, useState } from "react";
import { getResourceFileThumbnail } from "../domain/mediaAssets";
import { fileMediaKindFromPath } from "../domain/mediaKind";
import { useInViewOnce } from "../hooks/useInViewOnce";
import { useVideoPosterData } from "../hooks/useVideoPosterData";

export type MediaRefKind = "image" | "video" | "file";

// 与新建窗口标记（StashEditor [Image|Video|File #N] 胶囊）同族的只读引用
// 胶囊：thumb 缩略位（图片=资源缩略图、视频=封面帧（useVideoPosterData，
// 与卡片海报共享抽帧缓存）、文件=mask 图标/图片文件缩略）+ 编号标签，
// 点击由调用方打开完整预览（MediaRefLightbox）。编号由调用方按出现顺序
// 传入（0 基）——与新建窗口「先出现者先编号」语义一致。缩略取数经
// useInViewOnce 懒加载（content-visibility 只省绘制拦不住请求，长文档
// 深处的胶囊在滚近前不发命令）。

const CAPSULE_THUMBNAIL_SIZE = 256;

interface MediaRefCapsuleProps {
  kind: MediaRefKind;
  /** 展示编号（0 基），渲染为 [Image|Video|File #N+1]。 */
  index: number;
  path: string;
  /** 媒体版本：视频抽帧与图片缩略的缓存失效键。 */
  version?: string;
  /** tooltip 原名（可缺省，缺省只展示路径）。 */
  name?: string;
  onOpen: () => void;
}

export function MediaRefCapsule({
  kind,
  index,
  path,
  version,
  name,
  onOpen,
}: MediaRefCapsuleProps) {
  const [imageUrl, setImageUrl] = useState("");
  const [thumbRef, inView] = useInViewOnce<HTMLSpanElement>();
  const wantsImageThumb = kind === "image"
    || (kind === "file" && fileMediaKindFromPath(path) === "image");
  // hook 恒调用（hooks 规则），enabled 只在视频分支 + 进视口后开启——
  // 其余类型与视口外胶囊零取数。
  const { dataUrl: videoFrame } = useVideoPosterData(path, version, kind === "video" && inView);

  // 图片缩略与 ResourceFileImage 同尺寸请求（256）——Rust 侧 resource-thumbs
  // 缓存键不含尺寸，同尺寸命中同一份缓存；解不了的格式（svg/heic）保持
  // mask 图标占位（空缩略位），不放裂图。
  useEffect(() => {
    if (!wantsImageThumb || !inView) return;
    let cancelled = false;
    setImageUrl("");
    getResourceFileThumbnail(path, CAPSULE_THUMBNAIL_SIZE)
      .then((base64) => {
        // 缩略图命令恒回 JPEG（2026-12-05 传输编码，透明合成白底）。
  if (!cancelled && base64) setImageUrl(`data:image/jpeg;base64,${base64}`);
      })
      .catch(() => {});
    return () => {
      cancelled = true;
    };
  }, [wantsImageThumb, inView, path]);

  const label = kind === "image"
    ? `[Image #${index + 1}]`
    : kind === "video"
      ? `[Video #${index + 1}]`
      : `[File #${index + 1}]`;
  const thumbUrl = wantsImageThumb ? imageUrl : kind === "video" ? videoFrame ?? "" : "";

  return (
    <button
      type="button"
      className={`media-ref-capsule is-${kind}`}
      title={name ? `${name} · ${path}` : path}
      onClick={(event) => {
        event.stopPropagation();
        onOpen();
      }}
    >
      <span ref={thumbRef} className="media-ref-capsule-thumb">
        {thumbUrl ? <img src={thumbUrl} alt="" draggable={false} /> : null}
      </span>
      <span className="media-ref-capsule-label">{label}</span>
    </button>
  );
}
