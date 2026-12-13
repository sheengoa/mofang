// 工程 store 的全局三库 slice：角色/场景/道具三库列表与 CRUD，提示词库
// 同列于此（工程侧全局面板的第四个库，见 ProjectPanelKind）。列表按需拉
// 取（面板打开/关联时），project-changed 事件经 refresh 只刷新剧集侧；
// 三库列表的即时一致性由保存/删除后本域重拉保证。凡改动会体现在集概览
// 的（出场角色行、统计），保存/删除后顺带重取当前集。
import type { StateCreator } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectStoreState } from "../projectStore";
import type { ImageBinding, ProjectCharacter, ProjectLocation, ProjectProp, ProjectPrompt } from "./projectTypes";

export interface ProjectLibrarySlice {
  characters: ProjectCharacter[];
  locations: ProjectLocation[];
  props: ProjectProp[];
  prompts: ProjectPrompt[];

  loadCharacters: () => Promise<void>;
  saveCharacter: (
    payload: { id?: string; name: string; role_tag: string; bio: string; prompt: string; avatar_path: string; reference_paths: string; voice_path?: string },
  ) => Promise<boolean>;
  deleteCharacter: (id: string) => Promise<void>;
  /** 只改角色音色（详情窗音色行选择/清除；传空串清除）。 */
  setCharacterVoice: (id: string, voicePath: string) => Promise<void>;
  /** 只改三库实体参考图集（详情窗大图列表添加/移除；kind: character|location|prop）。 */
  setReferences: (kind: "character" | "location" | "prop", id: string, paths: string[]) => Promise<void>;
  /** 只改三库实体每图绑定（形象卡独立开关/音色/人设/提示词编辑，整体覆写）。 */
  setImageBindings: (kind: "character" | "location" | "prop", id: string, bindings: ImageBinding[]) => Promise<void>;

  loadLocations: () => Promise<void>;
  saveLocation: (
    payload: { id?: string; name: string; int_ext: string; time_hint: string; bio: string; prompt: string; ref_path: string },
  ) => Promise<boolean>;
  deleteLocation: (id: string) => Promise<void>;

  loadProps: () => Promise<void>;
  saveProp: (
    payload: { id?: string; name: string; bio: string; prompt: string; ref_path: string },
  ) => Promise<boolean>;
  deleteProp: (id: string) => Promise<void>;

  /** 集关联角色：整组替换（后端 delete + 批量插入），随后刷新概览。 */
  setEpisodeCharacters: (episodeId: string, characterIds: string[]) => Promise<void>;

  loadPrompts: (category?: string) => Promise<void>;
  savePrompt: (payload: {
    id?: string;
    title: string;
    content: string;
    category: string;
  }) => Promise<boolean>;
  deletePrompt: (id: string) => Promise<void>;
}

export const createLibrarySlice: StateCreator<ProjectStoreState, [], [], ProjectLibrarySlice> = (
  set,
  get,
) => ({
  characters: [],
  locations: [],
  props: [],
  prompts: [],

  loadCharacters: async () => {
    try {
      set({ characters: await invoke<ProjectCharacter[]>("project_list_characters") });
    } catch (error) {
      console.error("project_list_characters failed:", error);
    }
  },

  saveCharacter: async (payload) => {
    // Tauri 参数自动 camelCase 化：role_tag/... → roleTag/...。
    const args = {
      name: payload.name,
      roleTag: payload.role_tag,
      bio: payload.bio,
      prompt: payload.prompt,
      avatarPath: payload.avatar_path,
      referencePaths: payload.reference_paths,
      voicePath: payload.voice_path ?? "",
    };
    try {
      if (payload.id) {
        await invoke("project_update_character", { id: payload.id, ...args });
      } else {
        await invoke("project_create_character", args);
      }
      await get().loadCharacters();
      // 人设与形象图的改动会体现在集概览的出场角色行里。
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
      return true;
    } catch (error) {
      console.error("save character failed:", error);
      return false;
    }
  },

  setCharacterVoice: async (id, voicePath) => {
    try {
      await invoke("project_set_character_voice", { id, voicePath });
      await get().loadCharacters();
    } catch (error) {
      console.error("project_set_character_voice:", error);
    }
  },

  setReferences: async (kind, id, paths) => {
    try {
      await invoke("project_set_references", { kind, id, paths });
      if (kind === "character") await get().loadCharacters();
      else if (kind === "location") await get().loadLocations();
      else await get().loadProps();
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_set_references:", error);
    }
  },

  setImageBindings: async (kind, id, bindings) => {
    try {
      await invoke("project_set_image_bindings", { kind, id, bindings });
      if (kind === "character") await get().loadCharacters();
      else if (kind === "location") await get().loadLocations();
      else await get().loadProps();
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_set_image_bindings:", error);
    }
  },

  deleteCharacter: async (id) => {
    try {
      await invoke("project_delete_character", { id });
      await get().loadCharacters();
      const { currentEpisodeId } = get();
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_delete_character failed:", error);
    }
  },

  loadLocations: async () => {
    try {
      set({ locations: await invoke<ProjectLocation[]>("project_list_locations") });
    } catch (error) {
      console.error("project_list_locations failed:", error);
    }
  },

  saveLocation: async (payload) => {
    const args = {
      name: payload.name,
      intExt: payload.int_ext,
      timeHint: payload.time_hint,
      bio: payload.bio,
      prompt: payload.prompt,
      refPath: payload.ref_path,
    };
    try {
      if (payload.id) {
        await invoke("project_update_location", { id: payload.id, ...args });
      } else {
        await invoke("project_create_location", args);
      }
      await get().loadLocations();
      return true;
    } catch (error) {
      console.error("save location failed:", error);
      return false;
    }
  },

  deleteLocation: async (id) => {
    try {
      await invoke("project_delete_location", { id });
      await get().loadLocations();
    } catch (error) {
      console.error("project_delete_location failed:", error);
    }
  },

  loadProps: async () => {
    try {
      set({ props: await invoke<ProjectProp[]>("project_list_props") });
    } catch (error) {
      console.error("project_list_props failed:", error);
    }
  },

  saveProp: async (payload) => {
    const args = {
      name: payload.name,
      bio: payload.bio,
      prompt: payload.prompt,
      refPath: payload.ref_path,
    };
    try {
      if (payload.id) {
        await invoke("project_update_prop", { id: payload.id, ...args });
      } else {
        await invoke("project_create_prop", args);
      }
      await get().loadProps();
      return true;
    } catch (error) {
      console.error("save prop failed:", error);
      return false;
    }
  },

  deleteProp: async (id) => {
    try {
      await invoke("project_delete_prop", { id });
      await get().loadProps();
    } catch (error) {
      console.error("project_delete_prop failed:", error);
    }
  },

  setEpisodeCharacters: async (episodeId, characterIds) => {
    try {
      await invoke("project_set_episode_characters", { episodeId, characterIds });
      // 保存后概览重取即拿到最新出场角色与统计。
      await get().selectEpisode(episodeId);
      await get().loadCharacters();
    } catch (error) {
      console.error("project_set_episode_characters failed:", error);
    }
  },

  loadPrompts: async (category) => {
    try {
      const args = category && category.trim() ? { category: category.trim() } : undefined;
      set({ prompts: await invoke<ProjectPrompt[]>("project_list_prompts", args) });
    } catch (error) {
      console.error("project_list_prompts failed:", error);
    }
  },

  savePrompt: async (payload) => {
    const args = { title: payload.title, content: payload.content, category: payload.category };
    try {
      if (payload.id) {
        await invoke("project_update_prompt", { id: payload.id, ...args });
      } else {
        await invoke("project_create_prompt", args);
      }
      await get().loadPrompts();
      return true;
    } catch (error) {
      console.error("save prompt failed:", error);
      return false;
    }
  },

  deletePrompt: async (id) => {
    try {
      await invoke("project_delete_prompt", { id });
      await get().loadPrompts();
    } catch (error) {
      console.error("project_delete_prompt failed:", error);
    }
  },
});
