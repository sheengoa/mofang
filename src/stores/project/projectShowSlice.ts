// 工程 store 的视图与剧集 slice：文件/工程视图切换、剧/集列表与选中
// （选中位置记忆到 localStorage）、集 CRUD 与概览重取（selectEpisode/
// refresh）。三库、场景镜头、画布等其余主题在同目录各自的 slice 文件，
// 跨区调用一律经 get() 走组合后的完整 store。
import type { StateCreator } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectStoreState } from "../projectStore";
import type { ProjectEpisodeStatus } from "../../domain/projectView";
import type {
  EpisodeOverview,
  ProjectEpisode,
  ProjectShow,
  ResourceViewMode,
} from "./projectTypes";
import {
  EPISODE_STORAGE_KEY,
  SHOW_STORAGE_KEY,
  VIEW_STORAGE_KEY,
  initialView,
  readStored,
  writeStored,
} from "./persist";
import { reorderList } from "./reorderList";

// 概览请求序号：切集/静默刷新并发时只接受最后一次响应（防旧数据闪现）。
let overviewRequestSeq = 0;

export interface ProjectShowSlice {
  view: ResourceViewMode;
  shows: ProjectShow[];
  showsLoading: boolean;
  currentShowId: string | null;
  episodes: ProjectEpisode[];
  currentEpisodeId: string | null;
  overview: EpisodeOverview | null;
  overviewLoading: boolean;

  setView: (view: ResourceViewMode) => void;
  loadShows: () => Promise<void>;
  selectShow: (showId: string) => Promise<void>;
  createShow: (name: string) => Promise<ProjectShow | null>;
  renameShow: (id: string, name: string) => Promise<void>;
  deleteShow: (id: string) => Promise<void>;
  createEpisode: (showId: string, title: string) => Promise<ProjectEpisode | null>;
  updateEpisode: (
    id: string,
    patch: { title: string; status: ProjectEpisodeStatus; script_path: string },
  ) => Promise<void>;
  deleteEpisode: (id: string) => Promise<void>;
  /** 树内上下移动集：本地换位 + 后端全量顺序回写。 */
  moveEpisode: (episodeId: string, direction: -1 | 1) => Promise<void>;
  /** 修改集号（1-999，同剧内唯一；冲突报错返回 false）。 */
  updateEpisodeNumber: (id: string, number: number) => Promise<boolean>;
  selectEpisode: (episodeId: string) => Promise<void>;
  /** 后端 project-changed 事件后的整体重取：保持当前选中位置不变。 */
  refresh: () => Promise<void>;
}

export const createShowSlice: StateCreator<ProjectStoreState, [], [], ProjectShowSlice> = (
  set,
  get,
) => ({
  view: initialView(),
  shows: [],
  showsLoading: false,
  currentShowId: null,
  episodes: [],
  currentEpisodeId: null,
  overview: null,
  overviewLoading: false,

  setView: (view) => {
    writeStored(VIEW_STORAGE_KEY, view);
    set({ view });
  },

  loadShows: async () => {
    set({ showsLoading: true });
    try {
      const shows = await invoke<ProjectShow[]>("project_list_shows");
      const storedShow = readStored(SHOW_STORAGE_KEY);
      const currentShowId =
        shows.some((show) => show.id === storedShow) || (storedShow === null && shows.length > 0)
          ? storedShow ?? shows[0].id
          : (shows[0]?.id ?? null);
      set({ shows, currentShowId });
      if (currentShowId) {
        await get().selectShow(currentShowId);
      } else {
        set({ episodes: [], currentEpisodeId: null, overview: null });
      }
    } catch (error) {
      console.error("project_list_shows failed:", error);
      set({ shows: [], currentShowId: null, episodes: [], currentEpisodeId: null, overview: null });
    } finally {
      set({ showsLoading: false });
    }
  },

  selectShow: async (showId) => {
    set({ currentShowId: showId, episodes: [], currentEpisodeId: null, overview: null });
    writeStored(SHOW_STORAGE_KEY, showId);
    try {
      const episodes = await invoke<ProjectEpisode[]>("project_list_episodes", { showId });
      const storedEpisode = readStored(EPISODE_STORAGE_KEY);
      const currentEpisodeId = episodes.some((e) => e.id === storedEpisode)
        ? storedEpisode
        : (episodes[0]?.id ?? null);
      set({ episodes, currentEpisodeId });
      writeStored(EPISODE_STORAGE_KEY, currentEpisodeId);
      if (currentEpisodeId) {
        await get().selectEpisode(currentEpisodeId);
      }
    } catch (error) {
      console.error("project_list_episodes failed:", error);
      set({ episodes: [], currentEpisodeId: null });
    }
  },

  createShow: async (name) => {
    try {
      const created = await invoke<ProjectShow>("project_create_show", { name });
      await get().refresh();
      return created;
    } catch (error) {
      console.error("project_create_show failed:", error);
      return null;
    }
  },

  renameShow: async (id, name) => {
    try {
      await invoke("project_rename_show", { id, name });
      await get().refresh();
    } catch (error) {
      console.error("project_rename_show failed:", error);
    }
  },

  deleteShow: async (id) => {
    try {
      await invoke("project_delete_show", { id });
      const wasCurrent = get().currentShowId === id;
      await get().loadShows();
      if (!wasCurrent) {
        // 删除非当前剧无需切位；loadShows 已按存储的选中恢复。
        return;
      }
      writeStored(SHOW_STORAGE_KEY, get().currentShowId);
      writeStored(EPISODE_STORAGE_KEY, get().currentEpisodeId);
    } catch (error) {
      console.error("project_delete_show failed:", error);
    }
  },

  createEpisode: async (showId, title) => {
    try {
      const created = await invoke<ProjectEpisode>("project_create_episode", { showId, title });
      const episodes = await invoke<ProjectEpisode[]>("project_list_episodes", { showId });
      set({ episodes, currentEpisodeId: created.id });
      writeStored(EPISODE_STORAGE_KEY, created.id);
      await get().selectEpisode(created.id);
      return created;
    } catch (error) {
      console.error("project_create_episode failed:", error);
      return null;
    }
  },

  updateEpisode: async (id, patch) => {
    try {
      await invoke("project_update_episode", {
        id,
        title: patch.title,
        status: patch.status,
        scriptPath: patch.script_path,
      });
      await get().refresh();
    } catch (error) {
      console.error("project_update_episode failed:", error);
    }
  },

  deleteEpisode: async (id) => {
    try {
      await invoke("project_delete_episode", { id });
      await get().refresh();
    } catch (error) {
      console.error("project_delete_episode failed:", error);
    }
  },

  moveEpisode: async (episodeId, direction) => {
    const episodes = get().episodes;
    const index = episodes.findIndex((episode) => episode.id === episodeId);
    const target = index + direction;
    if (index < 0 || target < 0 || target >= episodes.length) return;
    const reordered = reorderList(episodes, index, target);
    const ids = reordered.map((episode) => episode.id);
    // 本地先行换位（树的即时反馈），后端按新顺序重写 sort_order，失败回滚。
    set({ episodes: reordered });
    try {
      await invoke("project_reorder_episodes", { ids });
    } catch (error) {
      console.error("project_reorder_episodes failed:", error);
      set({ episodes });
    }
  },

  updateEpisodeNumber: async (id, number) => {
    if (!Number.isInteger(number) || number < 1 || number > 999) return false;
    const episode = get().episodes.find((item) => item.id === id);
    if (!episode) return false;
    try {
      await invoke("project_update_episode", {
        id,
        number,
        title: episode.title,
        status: episode.status,
        scriptPath: episode.script_path,
      });
      await get().refresh();
      return true;
    } catch (error) {
      console.error("project_update_episode number failed:", error);
      return false;
    }
  },

  selectEpisode: async (episodeId) => {
    // 同一集的静默刷新保留旧概览，避免项目变更（例如搜索框选中一个
    // 新节点）让画布先卸载再挂载，造成整块视图闪烁。真正切集时仍清空
    // 旧概览，防止不同集的数据短暂串屏。
    const current = get();
    const requestSeq = ++overviewRequestSeq;
    const keepOverview = current.currentEpisodeId === episodeId && current.overview?.episode.id === episodeId;
    set({ currentEpisodeId: episodeId, overview: keepOverview ? current.overview : null, overviewLoading: true });
    writeStored(EPISODE_STORAGE_KEY, episodeId);
    try {
      const overview = await invoke<EpisodeOverview>("project_get_episode_overview", {
        episodeId,
      });
      // 请求期间可能已切走：以最新选中为准，避免旧数据闪现。
      if (get().currentEpisodeId !== episodeId || requestSeq !== overviewRequestSeq) return;
      set({ overview, overviewLoading: false });
    } catch (error) {
      if (get().currentEpisodeId !== episodeId || requestSeq !== overviewRequestSeq) return;
      console.error("project_get_episode_overview failed:", error);
      set({ overview: null, overviewLoading: false });
    }
  },

  refresh: async () => {
    const { currentShowId, currentEpisodeId, view } = get();
    // 文件视图下没有工程数据在屏，等切到工程视图时 loadShows 全量取。
    if (view !== "project") return;
    try {
      const shows = await invoke<ProjectShow[]>("project_list_shows");
      const nextShowId = shows.some((s) => s.id === currentShowId)
        ? currentShowId
        : (shows[0]?.id ?? null);
      set({ shows, currentShowId: nextShowId });
      writeStored(SHOW_STORAGE_KEY, nextShowId);
      if (!nextShowId) {
        set({ episodes: [], currentEpisodeId: null, overview: null });
        return;
      }
      const episodes = nextShowId === currentShowId
        ? await invoke<ProjectEpisode[]>("project_list_episodes", { showId: nextShowId })
        : [];
      const nextEpisodeId = episodes.some((e) => e.id === currentEpisodeId)
        ? currentEpisodeId
        : (episodes[0]?.id ?? null);
      // 换剧时走 selectShow 的完整恢复（含存储回写）；同剧则仅刷新集列表
      // 与概览，保住当前选中。
      if (nextShowId !== currentShowId) {
        await get().selectShow(nextShowId);
        return;
      }
      set({ episodes, currentEpisodeId: nextEpisodeId });
      writeStored(EPISODE_STORAGE_KEY, nextEpisodeId);
      if (nextEpisodeId) await get().selectEpisode(nextEpisodeId);
      else set({ overview: null });
    } catch (error) {
      console.error("project refresh failed:", error);
    }
  },
});
