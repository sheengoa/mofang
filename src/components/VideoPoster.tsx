import { useEffect, useRef, useState } from "react";
import { mediaRatioKey, rememberMediaRatio } from "../domain/mediaRatios";
import { useVideoPosterData } from "../hooks/useVideoPosterData";
import { Icons } from "./Icons";

/**
 * 视频封面帧（卡片唯一出口；抽帧实现在 domain/videoPoster，与媒体胶囊
 * /新建窗口视频标记共享缓存）：进入视口后才取数，命中已持久化海报或
 * 现场抽到代表性帧（约 10% 处）即渲染这张图，此后不再取流——几百个视频
 * 的库靠它保住列表流畅。元数据/寻帧失败保持图标占位。画布铺底虚影 +
 * 前景完整帧，仅绘制不读回像素，无跨源限制。
 */
export interface VideoPosterProps {
  path: string;
  version?: string;
  fallbackLabel: string;
  /** 占位图标的样式类：调用方各自的视觉体系不同。 */
  iconClassName?: string;
}

export function VideoPoster({
  path,
  version,
  fallbackLabel,
  iconClassName = "resource-card-visual-icon",
}: VideoPosterProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const [inView, setInView] = useState(false);
  // 取数收口在 useVideoPosterData（进视口才启动；海报/现场抽帧两路）。
  const { dataUrl, failed } = useVideoPosterData(path, version, inView);

  useEffect(() => {
    const element = containerRef.current;
    if (!element) return;
    const observer = new IntersectionObserver(
      ([entry]) => {
        if (entry.isIntersecting) {
          setInView(true);
          observer.disconnect();
        }
      },
      { rootMargin: "200px" },
    );
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // 寻到的帧画到低分辨率画布上放大 + 模糊作铺底虚影（dataURL 图像无
  // 跨源限制——live 分支时代的 drawImage 同源语义）。dataUrl 清空（路径
  // 切换重取）时同步清画布，避免残留上一支视频的模糊帧。
  useEffect(() => {
    const canvas = canvasRef.current;
    const context = canvas?.getContext("2d");
    if (!canvas || !context) return;
    if (!dataUrl) {
      context.clearRect(0, 0, canvas.width, canvas.height);
      return;
    }
    const image = new Image();
    image.onload = () => context.drawImage(image, 0, 0, canvas.width, canvas.height);
    image.src = dataUrl;
  }, [dataUrl]);

  return (
    <div ref={containerRef} className="resource-video-poster" aria-hidden="true">
      <canvas ref={canvasRef} className="resource-video-poster-bg" width={48} height={27} />
      {dataUrl && (
        <img
          className="resource-video-poster-frame is-ready"
          src={dataUrl}
          alt=""
          draggable={false}
          onLoad={(event) => {
            // 海报等比导出（现场抽帧与持久化缓存同规格），natural 宽高
            // 即视频原始比例（原生比例预览数据源）。
            rememberMediaRatio(
              mediaRatioKey(path, version),
              event.currentTarget.naturalWidth,
              event.currentTarget.naturalHeight,
            );
          }}
        />
      )}
      {(!inView || failed || !dataUrl) && (
        <div className="resource-video-poster-placeholder">
          <span className={iconClassName}>{Icons.video}</span>
          <span>{fallbackLabel}</span>
        </div>
      )}
    </div>
  );
}
