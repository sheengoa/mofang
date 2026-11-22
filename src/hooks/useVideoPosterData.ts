import { useEffect, useState } from "react";
import { resolveResourceMediaUrl } from "../domain/mediaUrl";
import {
  captureVideoPosterFrame,
  loadSavedVideoPosterDataUrl,
} from "../domain/videoPoster";

/**
 * 视频海报帧数据（卡片封面 VideoPoster 与媒体胶囊 MediaRefCapsule 共用）：
 * enabled 门控（卡片进视口才开始，胶囊挂载即取），先查已持久化海报，
 * 未命中经 domain/videoPoster 现场抽帧。failed 覆盖地址解析失败与解码
 * 失败（WebView 解不动的编码），调用方退图标占位；路径/版本/enabled
 * 变化即重取，取消保护收口在 effect 内。
 */
export function useVideoPosterData(
  path: string,
  version?: string,
  enabled = true,
): { dataUrl: string | null; failed: boolean } {
  const [dataUrl, setDataUrl] = useState<string | null>(null);
  const [failed, setFailed] = useState(false);

  useEffect(() => {
    setDataUrl(null);
    setFailed(false);
    if (!enabled) return;
    let cancelled = false;
    void (async () => {
      const saved = await loadSavedVideoPosterDataUrl(path);
      if (cancelled) return;
      if (saved) {
        setDataUrl(saved);
        return;
      }
      try {
        const src = await resolveResourceMediaUrl(path, version);
        if (cancelled) return;
        const frame = await captureVideoPosterFrame(path, src);
        if (cancelled) return;
        if (frame) setDataUrl(frame);
        else setFailed(true);
      } catch {
        if (!cancelled) setFailed(true);
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [path, version, enabled]);

  return { dataUrl, failed };
}
