// 工程 store 的搜索定位 slice：跨视图定位请求（工程侧要求切到文件视图）、
// 工程侧全局面板（三库 + 提示词库）的开合、工程跨表搜索。
import type { StateCreator } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectStoreState } from "../projectStore";
import type { ProjectLibraryPanelState, ProjectPanelKind, ProjectSearchItem } from "./projectTypes";
import { VIEW_STORAGE_KEY, writeStored } from "./persist";

export interface ProjectLocateSlice {
  locateRequest: { path: string; token: number } | null;
  libraryPanel: ProjectLibraryPanelState | null;
  searchResults: ProjectSearchItem[];
  searchLoading: boolean;

  /** 跨视图定位请求：工程侧要求切到文件视图并选中 path 首段分组。 */
  locateInFileView: (relativePath: string) => void;
  /** 文件视图消费定位请求后清除（token 递增保证同路径重复定位也生效）。 */
  consumeLocateRequest: () => { path: string; token: number } | null;

  openLibraryPanel: (kind: ProjectPanelKind) => void;
  closeLibraryPanel: () => void;
  /** 工程跨表搜索（防抖由调用方负责）。 */
  runProjectSearch: (query: string) => Promise<void>;
}

export const createLocateSlice: StateCreator<ProjectStoreState, [], [], ProjectLocateSlice> = (
  set,
  get,
) => ({
  locateRequest: null,
  libraryPanel: null,
  searchResults: [],
  searchLoading: false,

  locateInFileView: (relativePath) => {
    const { locateRequest } = get();
    set({
      view: "file",
      locateRequest: { path: relativePath, token: (locateRequest?.token ?? 0) + 1 },
    });
    writeStored(VIEW_STORAGE_KEY, "file");
  },

  consumeLocateRequest: () => {
    const { locateRequest } = get();
    if (!locateRequest) return null;
    set({ locateRequest: null });
    return locateRequest;
  },

  openLibraryPanel: (kind) => {
    set({ libraryPanel: { kind, mode: "browse" } });
  },

  closeLibraryPanel: () => {
    set({ libraryPanel: null });
  },

  runProjectSearch: async (query) => {
    const keyword = query.trim();
    if (!keyword) {
      set({ searchResults: [], searchLoading: false });
      return;
    }
    set({ searchLoading: true });
    try {
      const results = await invoke<ProjectSearchItem[]>("project_search", { query: keyword });
      set({ searchResults: results, searchLoading: false });
    } catch (error) {
      console.error("project_search failed:", error);
      set({ searchResults: [], searchLoading: false });
    }
  },
});
