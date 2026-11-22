// 领域层：视频封面帧（海报）加载与现场抽帧的唯一实现。
// 消费方：卡片封面（components/VideoPoster）、媒体引用胶囊
// （components/MediaRefCapsule）、新建窗口视频标记（StashEditor）——
// 先查已持久化海报（Rust video-posters/ 缓存，键=路径+大小+mtime），
// 未命中再命令式 <video> 现场抽帧并落盘，抽一次全应用共享。
// WebView 解不动的编码（H.265 等）返回 null，调用方退图标占位。
import { loadResourceVideoPoster, saveResourceVideoPoster } from "./mediaAssets";

/** 已持久化海报转 dataURL；未生成/读取失败返回 null。 */
export async function loadSavedVideoPosterDataUrl(path: string): Promise<string | null> {
  try {
    const base64 = await loadResourceVideoPoster(path);
    return base64 ? `data:image/jpeg;base64,${base64}` : null;
  } catch {
    return null;
  }
}

/**
 * 现场抽帧：隐藏 <video>（detach 状态即可取流解码）加载元数据 → seek 到
 * 约代表性位置（10% 处封顶 3s，首帧常为黑场；seek 失败退 0.04s 首帧）→
 * 640px JPEG 导出并持久化（canvas 被污染时 toDataURL 抛错——媒体服务对
 * 本地路径恒带 ACAO 头，只有远程无 CORS 地址会走到，放弃持久化返回
 * null）→ 返回 dataURL。任何失败（元数据超时/解码失败/寻帧失败）返回
 * null 并清理元素；timeoutMs 兜底防挂死（jsdom 等无解码器环境永不回调）。
 * document.createElement 而非 JSX——架构守卫规则 3 的 <video> 白名单不扩面。
 */
export function captureVideoPosterFrame(
  path: string,
  src: string,
  timeoutMs = 12_000,
): Promise<string | null> {
  return new Promise((resolve) => {
    const video = document.createElement("video");
    let settled = false;
    const finish = (result: string | null) => {
      if (settled) return;
      settled = true;
      window.clearTimeout(timer);
      video.removeEventListener("loadedmetadata", handleLoadedMetadata);
      video.removeEventListener("seeked", handleSeeked);
      video.removeEventListener("error", handleError);
      video.removeAttribute("src");
      video.load();
      resolve(result);
    };
    const timer = window.setTimeout(() => finish(null), timeoutMs);
    const exportFrame = () => {
      if (!(video.videoWidth > 0 && video.videoHeight > 0)) return null;
      try {
        const canvas = document.createElement("canvas");
        canvas.width = 640;
        canvas.height = Math.max(1, Math.round((640 * video.videoHeight) / video.videoWidth));
        const context = canvas.getContext("2d");
        if (!context) return null;
        context.drawImage(video, 0, 0, canvas.width, canvas.height);
        const dataUrl = canvas.toDataURL("image/jpeg", 0.72);
        void saveResourceVideoPoster(path, dataUrl).catch(() => {});
        return dataUrl;
      } catch {
        return null;
      }
    };
    const handleLoadedMetadata = () => {
      const target = Number.isFinite(video.duration) && video.duration > 0
        ? Math.min(video.duration * 0.1, 3)
        : 0.04;
      try {
        video.currentTime = target;
      } catch {
        finish(exportFrame());
      }
    };
    const handleSeeked = () => finish(exportFrame());
    const handleError = () => finish(null);
    video.addEventListener("loadedmetadata", handleLoadedMetadata);
    video.addEventListener("seeked", handleSeeked);
    video.addEventListener("error", handleError);
    video.muted = true;
    video.preload = "metadata";
    video.crossOrigin = "anonymous";
    video.src = src;
  });
}
