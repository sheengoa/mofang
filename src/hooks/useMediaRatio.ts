import { useSyncExternalStore } from "react";
import { getMediaRatio, subscribeMediaRatios } from "../domain/mediaRatios";

// 媒体宽高比的订阅入口（原生比例预览的消费侧唯一挂载点）：key 变化
// 自动切换快照；未测量返回 null（调用方回退统一比例）。
// useSyncExternalStore 保证批量上报时只有快照真正变化的卡片重渲染。

export function useMediaRatio(key: string | null): number | null {
  return useSyncExternalStore(
    subscribeMediaRatios,
    () => (key ? getMediaRatio(key) : null),
  );
}
