// 工程 store 的画布记忆 slice：画布布局落库、手动工作流连线、片段与片段
// 输入口连线、集输出来源与集关联（场景/道具，画布资料框用）。策略与剧集
// slice 不同：画布自身是事实来源，多数动作「本地即时回写 + 静默落库」，
// 不触发 overview 重取（拖拽/连线不闪）。
import type { StateCreator } from "zustand";
import { invoke } from "@tauri-apps/api/core";
import type { ProjectStoreState } from "../projectStore";
import type {
  ProjectAsset,
  ProjectAssetLink,
  ProjectNodeLink,
  ProjectSegment,
} from "./projectTypes";

// ── 刚建连线行的「乐观 id → 行参数」旁路缓存 ──
// linkNode 先乐观追加一行（id=local-*），落库重取后后端行的 id 会换代；
// 切线/断线若只按 id 查渲染期快照，撞上换代窗口就查不到（用户实测
// 「摘线后快速断线失效」的根源）。linkNode 时顺手记下行参数，断线按 id
// 查不到时按参数兜底 unlink（unlink 按参数幂等，语义与常规断线一致）。
const linkRowCache = new Map<
  string,
  { fromKind: string; fromId: string; toSegment: string; toPort: string; ownerKey: string }
>();
function rememberLinkRow(
  id: string,
  row: { fromKind: string; fromId: string; toSegment: string; toPort: string; ownerKey: string },
) {
  linkRowCache.set(id, row);
  // 上限防涨：只服务「刚画完就断」的窄窗口，留最近 100 条绰绰有余。
  if (linkRowCache.size > 100) {
    const oldest = linkRowCache.keys().next().value;
    if (oldest !== undefined) linkRowCache.delete(oldest);
  }
}
export function recallLinkRow(id: string) {
  return linkRowCache.get(id);
}

export interface ProjectCanvasSlice {
  /** 批量保存画布布局（素材/镜头/场景坐标）：本地即时更新 + 静默落库，
   *  不触发 overview 重取（拖拽结束才调用，画布自身是事实来源）。 */
  saveCanvasLayout: (payload: {
    assets: { id: string; x: number | null; y: number | null; w: number | null }[];
    shots: { id: string; x: number | null; y: number | null }[];
    scenes: { id: string; x: number | null; y: number | null }[];
    segments?: { id: string; x: number | null; y: number | null }[];
  }) => Promise<void>;
  /** 手动连出工作流参考线（重复幂等）；成功后本地追加并返回连线。 */
  linkAssets: (fromAsset: string, toAsset: string, label?: string) => Promise<ProjectAssetLink | null>;
  /** 摘除一条手动连线（按两端素材，方向不限）。 */
  unlinkAssets: (fromAsset: string, toAsset: string) => Promise<void>;
  /** 设置本集成片输出来源（素材 id 或 "shot:<id>"；null 清除）。 */
  setEpisodeOutput: (episodeId: string, outputAssetId: string | null) => Promise<void>;
  /** 本集出场场景关联（整组替换）。 */
  setEpisodeLocations: (episodeId: string, locationIds: string[]) => Promise<void>;
  /** 本集出场道具关联（整组替换；与镜头挂靠按并集并存）。 */
  setEpisodeProps: (episodeId: string, propIds: string[]) => Promise<void>;
  /** 新建空片段（排到拼接序末尾），失败返回 null。 */
  addSegment: (episodeId: string) => Promise<ProjectSegment | null>;
  removeSegment: (id: string) => Promise<void>;
  moveSegment: (id: string, direction: -1 | 1) => Promise<void>;
  /** 挂靠/清除片段产出视频。 */
  setSegmentAsset: (id: string, assetId: string | null) => Promise<void>;
  /** 片段输入口连线（幂等）：本地即时追加 + 落库。ownerKey 为发出节点
   *  身份（grp:<组id>），资料组的线归属标记；缺省空串 = 非组来源。 */
  linkNode: (
    episodeId: string,
    fromKind: ProjectNodeLink["from_kind"],
    fromId: string,
    toSegment: string,
    toPort: ProjectNodeLink["to_port"],
    ownerKey?: string,
  ) => Promise<void>;
  /** 摘除片段输入口连线：本地即时过滤 + 落库。ownerKey 传入时只删该
   *  owner 名下的行（组线精确匹配），缺省按历史语义全删。 */
  unlinkNode: (
    fromKind: ProjectNodeLink["from_kind"],
    fromId: string,
    toSegment: string,
    toPort: ProjectNodeLink["to_port"],
    ownerKey?: string,
  ) => Promise<void>;
}

export const createCanvasSlice: StateCreator<ProjectStoreState, [], [], ProjectCanvasSlice> = (
  set,
  get,
) => ({
  saveCanvasLayout: async (payload) => {
    // 本地即时回写（overview 内嵌结构的对应字段），静默落库；失败仅
    // 记日志，画布保留用户摆位、下次改动会再保存。
    const overview = get().overview;
    if (overview) {
      const assetMap = new Map(payload.assets.map((item) => [item.id, item]));
      const shotMap = new Map(payload.shots.map((item) => [item.id, item]));
      const sceneMap = new Map(payload.scenes.map((item) => [item.id, item]));
      const segmentMap = new Map((payload.segments ?? []).map((item) => [item.id, item]));
      const patchAsset = (asset: ProjectAsset): ProjectAsset => {
        const patch = assetMap.get(asset.id);
        return patch
          ? { ...asset, canvas_x: patch.x, canvas_y: patch.y, canvas_w: patch.w }
          : asset;
      };
      set({
        overview: {
          ...overview,
          loose_assets: overview.loose_assets.map(patchAsset),
          segments: overview.segments.map((segment) => {
            const patch = segmentMap.get(segment.id);
            return patch
              ? { ...segment, canvas_x: patch.x, canvas_y: patch.y }
              : segment;
          }),
          scenes: overview.scenes.map((scene) => {
            const scenePatch = sceneMap.get(scene.id);
            return {
              ...scene,
              canvas_x: scenePatch ? scenePatch.x : scene.canvas_x,
              canvas_y: scenePatch ? scenePatch.y : scene.canvas_y,
              shots: scene.shots.map((shot) => {
                const shotPatch = shotMap.get(shot.id);
                return shotPatch
                  ? { ...shot, canvas_x: shotPatch.x, canvas_y: shotPatch.y }
                  : {
                      ...shot,
                      assets: shot.assets.map(patchAsset),
                    };
              }),
            };
          }),
        },
      });
    }
    try {
      await invoke("project_save_canvas_layout", { payload });
    } catch (error) {
      console.error("project_save_canvas_layout failed:", error);
    }
  },

  linkAssets: async (fromAsset, toAsset, label) => {
    try {
      const link = await invoke<ProjectAssetLink>("project_link_assets", {
        fromAsset,
        toAsset,
        label: label ?? "",
      });
      const overview = get().overview;
      if (overview && !overview.links.some((item) => item.id === link.id)) {
        set({ overview: { ...overview, links: [...overview.links, link] } });
      }
      return link;
    } catch (error) {
      console.error("project_link_assets failed:", error);
      return null;
    }
  },

  unlinkAssets: async (fromAsset, toAsset) => {
    try {
      await invoke("project_unlink_assets", { fromAsset, toAsset });
      const overview = get().overview;
      if (overview) {
        set({
          overview: {
            ...overview,
            links: overview.links.filter(
              (item) =>
                !(
                  (item.from_asset === fromAsset && item.to_asset === toAsset) ||
                  (item.from_asset === toAsset && item.to_asset === fromAsset)
                ),
            ),
          },
        });
      }
    } catch (error) {
      console.error("project_unlink_assets failed:", error);
    }
  },

  setEpisodeOutput: async (episodeId, outputAssetId) => {
    // 本地即时回写 + 静默落库（与 saveCanvasLayout 同策略：画布是事实
    // 来源，成片连线由 output_asset_id 推导渲染）。
    const overview = get().overview;
    if (overview && overview.episode.id === episodeId) {
      set({
        overview: {
          ...overview,
          episode: { ...overview.episode, output_asset_id: outputAssetId },
        },
      });
    }
    try {
      await invoke("project_set_episode_output", {
        id: episodeId,
        outputAssetId: outputAssetId ?? "",
      });
    } catch (error) {
      console.error("project_set_episode_output failed:", error);
    }
  },

  setEpisodeLocations: async (episodeId, locationIds) => {
    try {
      await invoke("project_set_episode_locations", { episodeId, locationIds });
      // 关联后概览重取：资料框新节点立即可见（与 setEpisodeCharacters 同策略；
      // 不重取则面板标记与画布都毫无反应，像点击失效）。
      await get().selectEpisode(episodeId);
    } catch (error) {
      console.error("project_set_episode_locations failed:", error);
    }
  },

  setEpisodeProps: async (episodeId, propIds) => {
    try {
      await invoke("project_set_episode_props", { episodeId, propIds });
      await get().selectEpisode(episodeId);
    } catch (error) {
      console.error("project_set_episode_props failed:", error);
    }
  },

  addSegment: async (episodeId) => {
    try {
      const segment = await invoke<ProjectSegment>("project_add_segment", { episodeId });
      const overview = get().overview;
      if (overview && overview.episode.id === episodeId) {
        set({ overview: { ...overview, segments: [...overview.segments, segment] } });
      }
      return segment;
    } catch (error) {
      console.error("project_add_segment failed:", error);
      return null;
    }
  },

  removeSegment: async (id) => {
    try {
      await invoke("project_remove_segment", { id });
      // 后端删除后重取当前集：不刷新的话画布上的片段节点不会消失
      //（Delete 键删除看起来「无效」的根因）。
      const currentEpisodeId = get().currentEpisodeId;
      if (currentEpisodeId) await get().selectEpisode(currentEpisodeId);
    } catch (error) {
      console.error("project_remove_segment failed:", error);
    }
  },

  moveSegment: async (id, direction) => {
    try {
      await invoke("project_move_segment", { id, direction });
    } catch (error) {
      console.error("project_move_segment failed:", error);
    }
  },

  setSegmentAsset: async (id, assetId) => {
    try {
      await invoke("project_set_segment_asset", { id, assetId: assetId ?? "" });
    } catch (error) {
      console.error("project_set_segment_asset failed:", error);
    }
  },

  linkNode: async (episodeId, fromKind, fromId, toSegment, toPort, ownerKey) => {
    // 本地即时追加（与 linkAssets 同策略），落库由后端幂等兜底。
    const overview = get().overview;
    if (overview) {
      const exists = overview.node_links.some(
        (item) =>
          item.from_kind === fromKind &&
          item.from_id === fromId &&
          item.to_segment === toSegment &&
          item.to_port === toPort &&
          (item.owner_key ?? "") === (ownerKey ?? ""),
      );
      if (!exists) {
        const localId = `local-${Date.now()}-${Math.floor(Math.random() * 1e6)}`;
        // 顺手记下「乐观 id → 行参数」：落库重取后后端行 id 换代，切线/
        // 断线按乐观 id 查不到时靠它兜底（见 recallLinkRow）。
        rememberLinkRow(localId, { fromKind, fromId, toSegment, toPort, ownerKey: ownerKey ?? "" });
        set({
          overview: {
            ...overview,
            node_links: [
              ...overview.node_links,
              { id: localId, from_kind: fromKind, from_id: fromId, to_segment: toSegment, to_port: toPort, owner_key: ownerKey ?? "" },
            ],
          },
        });
      }
    }
    try {
      await invoke("project_link_node", { episodeId, fromKind, fromId, toSegment, toPort, ownerKey: ownerKey ?? "" });
    } catch (error) {
      console.error("project_link_node failed:", error);
    }
  },

  unlinkNode: async (fromKind, fromId, toSegment, toPort, ownerKey) => {
    const overview = get().overview;
    if (overview) {
      set({
        overview: {
          ...overview,
          node_links: overview.node_links.filter(
            (item) =>
              !(
                item.from_kind === fromKind &&
                item.from_id === fromId &&
                item.to_segment === toSegment &&
                item.to_port === toPort &&
                (ownerKey ? (item.owner_key ?? "") === ownerKey : true)
              ),
          ),
        },
      });
    }
    try {
      await invoke("project_unlink_node", { fromKind, fromId, toSegment, toPort, ownerKey: ownerKey ?? null });
    } catch (error) {
      console.error("project_unlink_node failed:", error);
    }
  },
});
