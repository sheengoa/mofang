// 贴图窗（index.html?pin=1）：截图四动作之一「贴图」的落点窗口。
// 每贴一窗由 Rust 侧按需创建（screenshot/pins.rs），前端 mount 后拉取
// 展示数据（screenshot_pin_data，按窗口 label 精确取走即删）、按内容算
// 初始尺寸并经 screenshot_pin_fit 显示。交互：拖动 = data-tauri-drag-
// region；滚轮缩放（重算尺寸再 fit）；悬停右上角「置顶开关 / 关闭」。
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { resolveResourceMediaUrl } from "../../domain/mediaUrl";
import { pinDisplaySize } from "../../domain/screenshotGeometry";
import { Icons } from "../../components/Icons";
import "../../styles/screenshot.css";

interface PinData {
  path: string;
  width: number;
  height: number;
  opacity: number;
}

/** 滚轮缩放步进（每格 12%）。 */
const ZOOM_STEP = 1.12;
const MIN_ZOOM = 0.05;
const MAX_ZOOM = 8;
/** 初始适配的视口预算（逻辑 px，贴图窗首帧别撑满屏）。 */
const INITIAL_MAX_W = 560;
const INITIAL_MAX_H = 480;

export default function PinWindow() {
  const { t } = useTranslation();
  const [pinned, setPinned] = useState(true);
  const [opacity, setOpacity] = useState(80);
  const [url, setUrl] = useState("");
  const [ready, setReady] = useState(false);
  const frameRef = useRef<{ width: number; height: number }>({ width: 0, height: 0 });
  const zoomRef = useRef(1);
  const fitTimerRef = useRef<number | null>(null);

  const applyFit = useCallback((width: number, height: number) => {
    invoke("screenshot_pin_fit", { width, height }).catch(() => {});
  }, []);

  // 首次挂载：拉数据 → 加载图片 → 算初始尺寸 → fit（显示窗口）。
  useEffect(() => {
    let cancelled = false;
    invoke<PinData>("screenshot_pin_data")
      .then(async (data) => {
        if (cancelled) return;
        setOpacity(data.opacity);
        const url = await resolveResourceMediaUrl(data.path);
        if (cancelled) return;
        setUrl(url);
        const image = new Image();
        image.onload = () => {
          if (cancelled) return;
          frameRef.current = { width: image.naturalWidth, height: image.naturalHeight };
          const size = pinDisplaySize(
            image.naturalWidth,
            image.naturalHeight,
            1,
            INITIAL_MAX_W,
            INITIAL_MAX_H,
          );
          zoomRef.current = size.width / image.naturalWidth;
          setReady(true);
          applyFit(size.width, size.height);
        };
        image.onerror = () => {
          if (cancelled) return;
          // 图加载失败也显示窗口（报错占位），别留一个隐形窗。
          frameRef.current = { width: 240, height: 180 };
          setReady(true);
          applyFit(240, 180);
        };
        image.src = url;
      })
      .catch((e) => {
        console.error("[pin] pin data missing:", e);
      });
    return () => {
      cancelled = true;
      if (fitTimerRef.current !== null) window.clearTimeout(fitTimerRef.current);
    };
  }, [applyFit]);

  const zoomBy = useCallback(
    (factor: number) => {
      const frame = frameRef.current;
      if (frame.width <= 0) return;
      const next = Math.max(MIN_ZOOM, Math.min(MAX_ZOOM, zoomRef.current * factor));
      if (next === zoomRef.current) return;
      zoomRef.current = next;
      const size = pinDisplaySize(frame.width, frame.height, next, 16000, 16000);
      // 连续滚动防抖：停止 120ms 后一次性把窗口缩放到目标尺寸。
      if (fitTimerRef.current !== null) window.clearTimeout(fitTimerRef.current);
      fitTimerRef.current = window.setTimeout(() => applyFit(size.width, size.height), 120);
    },
    [applyFit],
  );

  const toggleTop = () => {
    const next = !pinned;
    setPinned(next);
    invoke("screenshot_pin_set_top", { pinned: next }).catch(() => {
      setPinned(!next);
    });
  };

  return (
    <div className="pin-window" data-tauri-drag-region style={{ opacity: opacity / 100 }}>
      {ready ? (
        <img className="pin-image" src={url} alt="" draggable={false} />
      ) : (
        <div className="pin-placeholder" data-tauri-drag-region />
      )}
      <div className="pin-controls">
        <button
          type="button"
          className={`pin-btn${pinned ? " on" : ""}`}
          aria-label={pinned ? t("screenshot.unpin") : t("screenshot.pinTop")}
          onClick={toggleTop}
        >
          {pinned ? Icons.pin : Icons.pinOff}
        </button>
        <button
          type="button"
          className="pin-btn"
          aria-label={t("screenshot.close")}
          onClick={() => {
            invoke("screenshot_pin_close").catch(() => {});
          }}
        >
          {Icons.close}
        </button>
      </div>
      {/* 滚轮缩放接收层：铺满全窗；drag-region 挂本层——图片与占位层
          pointer-events none 不吞事件，根节点属性会被本层遮住。 */}
      <div
        className="pin-wheel-zone"
        data-tauri-drag-region
        onWheel={(e) => {
          e.preventDefault();
          zoomBy(e.deltaY < 0 ? ZOOM_STEP : 1 / ZOOM_STEP);
        }}
      />
    </div>
  );
}
