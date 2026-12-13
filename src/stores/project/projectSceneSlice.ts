// 工程 store 的场景与镜头 slice：场景/镜头 CRUD 与排序、出镜关联，以及
// 素材挂靠（linkAsset/importAsset/unlinkAsset/updateAsset——挂靠目标就是
// 镜头，归于此处）。概览（scenes 含 shots）是唯一数据源，CRUD 后重取当
// 前集保持一致；排序先本地换位给即时反馈，失败靠重取回滚。
import type { StateCreator } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectStoreState } from "../projectStore";
import type { ProjectAsset } from "./projectTypes";
import { reorderList } from "./reorderList";

export interface ProjectSceneSlice {
  saveScene: (payload: {
    id?: string;
    episodeId: string;
    heading: string;
    locationId: string;
    note: string;
  }) => Promise<boolean>;
  deleteScene: (id: string) => Promise<void>;
  moveScene: (sceneId: string, direction: -1 | 1) => Promise<void>;
  saveShot: (payload: {
    id?: string;
    sceneId: string;
    description: string;
    dialogue: string;
    status: string;
    camera: string;
    duration: string;
  }) => Promise<boolean>;
  deleteShot: (id: string) => Promise<void>;
  moveShot: (shotId: string, direction: -1 | 1) => Promise<void>;
  /** 镜头出镜角色 / 道具：整组替换。 */
  setShotCharacters: (shotId: string, characterIds: string[]) => Promise<void>;
  setShotProps: (shotId: string, propIds: string[]) => Promise<void>;

  /** 把资源库文件挂进工程（集级散件或指定镜头）；同文件重复挂靠改写
   *  归属。filePath 为相对库根路径。 */
  linkAsset: (payload: {
    filePath: string;
    kind: string;
    name: string;
    episodeId: string;
    shotId: string;
  }) => Promise<ProjectAsset | null>;
  /** 库外文件导入并挂靠：后端复制进库根「未分组」→ 登记资源记录 →
   *  落工程档案。错误不吞（选择器负责展示），用户取消以外都应可见。 */
  importAsset: (payload: {
    sourcePath: string;
    episodeId: string;
    shotId: string;
  }) => Promise<ProjectAsset>;
  /** 摘除工程档案（仅删记录，文件不动）。 */
  unlinkAsset: (id: string) => Promise<void>;
  /** 更新素材档案（溯源链与归属调整）。 */
  updateAsset: (payload: {
    id: string;
    kind: string;
    name: string;
    episodeId: string;
    shotId: string;
    genFromAsset: string;
    genFromPrompt: string;
    genParams: string;
    audioRole: string;
  }) => Promise<void>;
}

export const createSceneSlice: StateCreator<ProjectStoreState, [], [], ProjectSceneSlice> = (
  set,
  get,
) => ({
  saveScene: async (payload) => {
    const args = { heading: payload.heading, locationId: payload.locationId, note: payload.note };
    try {
      if (payload.id) {
        await invoke("project_update_scene", { id: payload.id, ...args });
      } else {
        await invoke("project_create_scene", { episodeId: payload.episodeId, ...args });
      }
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
      return true;
    } catch (error) {
      console.error("save scene failed:", error);
      return false;
    }
  },

  deleteScene: async (id) => {
    try {
      await invoke("project_delete_scene", { id });
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_delete_scene failed:", error);
    }
  },

  moveScene: async (sceneId, direction) => {
    const overview = get().overview;
    const scenes = overview?.scenes ?? [];
    const index = scenes.findIndex((scene) => scene.id === sceneId);
    const target = index + direction;
    if (!overview || index < 0 || target < 0 || target >= scenes.length) return;
    const reordered = reorderList(scenes, index, target);
    const ids = reordered.map((scene) => scene.id);
    // 概览是场景列表唯一数据源：先本地换位给即时反馈，失败靠重取回滚。
    set({ overview: { ...overview, scenes: reordered } });
    try {
      await invoke("project_reorder_scenes", { episodeId: get().currentEpisodeId ?? "", ids });
    } catch (error) {
      console.error("project_reorder_scenes failed:", error);
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    }
  },

  saveShot: async (payload) => {
    try {
      if (payload.id) {
        await invoke("project_update_shot", {
          id: payload.id,
          description: payload.description,
          dialogue: payload.dialogue,
          status: payload.status,
          camera: payload.camera,
          duration: payload.duration,
        });
      } else {
        await invoke("project_create_shot", {
          sceneId: payload.sceneId,
          description: payload.description,
          dialogue: payload.dialogue,
        });
      }
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
      return true;
    } catch (error) {
      console.error("save shot failed:", error);
      return false;
    }
  },

  deleteShot: async (id) => {
    try {
      await invoke("project_delete_shot", { id });
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_delete_shot failed:", error);
    }
  },

  moveShot: async (shotId, direction) => {
    const overview = get().overview;
    if (!overview) return;
    const scene = overview.scenes.find((item) => item.shots.some((shot) => shot.id === shotId));
    if (!scene) return;
    const index = scene.shots.findIndex((shot) => shot.id === shotId);
    const target = index + direction;
    if (target < 0 || target >= scene.shots.length) return;
    const reordered = reorderList(scene.shots, index, target);
    const ids = reordered.map((shot) => shot.id);
    set({
      overview: {
        ...overview,
        scenes: overview.scenes.map((item) =>
          item.id === scene.id ? { ...item, shots: reordered } : item,
        ),
      },
    });
    try {
      await invoke("project_reorder_shots", { sceneId: scene.id, ids });
    } catch (error) {
      console.error("project_reorder_shots failed:", error);
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    }
  },

  setShotCharacters: async (shotId, characterIds) => {
    try {
      await invoke("project_set_shot_characters", { shotId, characterIds });
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_set_shot_characters failed:", error);
    }
  },

  setShotProps: async (shotId, propIds) => {
    try {
      await invoke("project_set_shot_props", { shotId, propIds });
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_set_shot_props failed:", error);
    }
  },

  linkAsset: async (payload) => {
    try {
      const asset = await invoke<ProjectAsset>("project_link_asset", {
        filePath: payload.filePath,
        kind: payload.kind,
        name: payload.name,
        episodeId: payload.episodeId,
        shotId: payload.shotId,
      });
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
      return asset;
    } catch (error) {
      console.error("project_link_asset failed:", error);
      return null;
    }
  },

  importAsset: async (payload) => {
    const asset = await invoke<ProjectAsset>("project_import_asset", {
      sourcePath: payload.sourcePath,
      episodeId: payload.episodeId,
      shotId: payload.shotId,
    });
    const { currentEpisodeId } = get();
    if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    return asset;
  },

  unlinkAsset: async (id) => {
    try {
      await invoke("project_unlink_asset", { id });
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_unlink_asset failed:", error);
    }
  },

  updateAsset: async (payload) => {
    try {
      await invoke("project_update_asset", {
        id: payload.id,
        kind: payload.kind,
        name: payload.name,
        episodeId: payload.episodeId,
        shotId: payload.shotId,
        genFromAsset: payload.genFromAsset,
        genFromPrompt: payload.genFromPrompt,
        genParams: payload.genParams,
        audioRole: payload.audioRole,
      });
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_update_asset failed:", error);
    }
  },
});
