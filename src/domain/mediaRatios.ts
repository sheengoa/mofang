// 领域层：媒体自然宽高比缓存——卡片预览框「原生比例排布」的唯一数据源。
// 比例由媒体元素自身上报（缩略图/海报帧 <img> 的 naturalWidth/Height、
// <video> 的 videoWidth/Height），写入方是各媒体组件的加载回调；缓存键
// 与媒体缓存同构（路径 + 文件版本），覆盖保存后自然失效取新。
// 进程内缓存不持久化：重启后随缩略图流式加载重新测量，与现有图片
// 逐张浮现行为一致。领域模块保持框架无关（不 import React）。

/** 超高素材钳制下限（宽/高比）：低于 1/2.1 的长截图按 1/2.1 展示，
 *  图内 contain + 「点开看全图」提示，不在列表里无限撑高。 */
export const PREVIEW_RATIO_MIN = 1 / 2.1;
/** 超宽素材钳制上限（全景接片等）：高于 3:1 的横幅按 3:1 展示，
 *  图内 contain 上下留白，避免一行卡片矮成纸条。 */
export const PREVIEW_RATIO_MAX = 3;

/** 预览框比例钳制：非有限/非正数回退方形，两端钳到上下限。 */
export function clampPreviewRatio(ratio: number): number {
  if (!Number.isFinite(ratio) || ratio <= 0) return 1;
  return Math.min(PREVIEW_RATIO_MAX, Math.max(PREVIEW_RATIO_MIN, ratio));
}

/** 比例缓存键：与媒体缓存同构（路径 + 版本），覆盖保存自然失效。 */
export function mediaRatioKey(path: string, version?: string | null): string {
  return version ? `${path}\u0000${version}` : path;
}

const ratios = new Map<string, number>();
const listeners = new Set<() => void>();

export function getMediaRatio(key: string): number | null {
  const ratio = ratios.get(key);
  return ratio === undefined ? null : ratio;
}

/** 媒体加载回调上报入口：宽高非法即忽略；比例变化才通知订阅者。 */
export function rememberMediaRatio(key: string, width: number, height: number): void {
  if (!key || !Number.isFinite(width) || !Number.isFinite(height)) return;
  if (width <= 0 || height <= 0) return;
  const ratio = width / height;
  if (getMediaRatio(key) === ratio) return;
  ratios.set(key, ratio);
  listeners.forEach((listener) => listener());
}

export function subscribeMediaRatios(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}
