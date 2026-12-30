// 翻译结果盖图层（2026-12-30）：绝对定位覆盖选区，canvas 铺满并把译文
// 画回原图（微信式就地盖图）。canvas pointer-events:none——层内的按下
// 透传给遮罩（可重新框选），只有右上角工具条可点（复制/关闭），工具条
// 由 index.tsx 的 closest(".screenshot-translate-layer") 排除出画框手势。
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";

import { Icons } from "../../components/Icons";
import type { ImageRect, Rect } from "../../domain/screenshotGeometry";
import { compositeTranslatedPng, drawTranslateResult, type FrameBytes, type TranslatePayload } from "./translateRender";

interface TranslateResultLayerProps {
  frame: FrameBytes;
  /** 选区在整帧中的图像像素矩形（payload 块坐标系的原点）。 */
  crop: ImageRect;
  /** 选区的 CSS 显示矩形（层定位，与遮罩坐标同系）。 */
  rect: Rect;
  payload: TranslatePayload;
  onClose: () => void;
  onError: (message: string) => void;
}

export function TranslateResultLayer({ frame, crop, rect, payload, onClose, onError }: TranslateResultLayerProps) {
  const { t } = useTranslation();
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [copied, setCopied] = useState(false);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!canvas) return;
    drawTranslateResult(canvas, frame, crop, payload.blocks);
  }, [frame, crop, payload]);

  const copyImage = () => {
    void compositeTranslatedPng(canvasRef.current).then((dataUrl) => {
      if (!dataUrl) {
        onError("合成译文图失败");
        return;
      }
      invoke("screenshot_copy_png_dataurl", { dataUrl })
        .then(() => {
          setCopied(true);
          window.setTimeout(() => setCopied(false), 1600);
        })
        .catch((e) => onError(String(e)));
    });
  };

  return (
    <div className="screenshot-translate-layer" style={{ left: rect.x, top: rect.y, width: rect.width, height: rect.height }}>
      <canvas ref={canvasRef} />
      <div className="screenshot-translate-bar">
        <button type="button" className="screenshot-bar-btn" aria-label={t("screenshot.translateCopy")} title={t("screenshot.translateCopy")} onClick={copyImage}>
          {copied ? t("common.copied") : Icons.copy}
        </button>
        <button type="button" className="screenshot-bar-btn screenshot-bar-close" aria-label={t("screenshot.cancel")} title={t("screenshot.cancel")} onClick={onClose}>
          {Icons.close}
        </button>
      </div>
    </div>
  );
}
