// 工程视图与选中位置的 localStorage 记忆：键名与读写封装，剧集 slice 与
// 搜索定位 slice（locateInFileView 也要把视图写回 file）共用。隐私模式等
// 存储不可用场景仅退化为不记忆，不影响功能。
import type { ResourceViewMode } from "./projectTypes";

export const VIEW_STORAGE_KEY = "resource_view_mode";
export const SHOW_STORAGE_KEY = "project_current_show";
export const EPISODE_STORAGE_KEY = "project_current_episode";

export function readStored(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

export function writeStored(key: string, value: string | null): void {
  try {
    if (value === null) window.localStorage.removeItem(key);
    else window.localStorage.setItem(key, value);
  } catch {
    // 隐私模式等存储不可用场景：仅退化为不记忆，不影响功能。
  }
}

export function initialView(): ResourceViewMode {
  return readStored(VIEW_STORAGE_KEY) === "project" ? "project" : "file";
}
