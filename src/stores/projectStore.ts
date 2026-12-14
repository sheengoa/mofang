// 工程域 store（AI 视频制作）：资源页工程视图的剧/集状态与 CRUD 对接。
// 这里只做组合与对外出口；store 体按主题拆在同目录 project/ 下（视图与
// 剧集 / 全局三库 / 场景与镜头 / 画布记忆 / 搜索定位），动作跨区调用一律
// 经 get() 走组合后的完整 store，行为与单文件时期一致。实体类型在
// project/projectTypes.ts，此处再出口：消费方继续从本文件导入，零改动。
// 后端实体与命令见 src-tauri/src/db/project/（schema.rs 为建表 SQL）；view 与选中项持久化到
// localStorage，重开窗口回到上次的视图与位置。
import { create } from "zustand";
import { createShowSlice, type ProjectShowSlice } from "./project/projectShowSlice";
import { createLibrarySlice, type ProjectLibrarySlice } from "./project/projectLibrarySlice";
import { createSceneSlice, type ProjectSceneSlice } from "./project/projectSceneSlice";
import { createCanvasSlice, type ProjectCanvasSlice } from "./project/projectCanvasSlice";
import { createLocateSlice, type ProjectLocateSlice } from "./project/projectLocateSlice";

// 实体与视图类型再出口：历史上全部从这里消费，保持 import 路径不变。
export type {
  EpisodeOverview,
  ImageBinding,
  ProjectAsset,
  ProjectAssetLink,
  ProjectCharacter,
  ProjectEpisode,
  ProjectLibraryPanelState,
  ProjectLocation,
  ProjectNodeLink,
  ProjectPanelKind,
  ProjectPrompt,
  ProjectProp,
  ProjectScene,
  ProjectSearchItem,
  ProjectSegment,
  ProjectShot,
  ProjectShow,
  ResourceViewMode,
} from "./project/projectTypes";
export { recallLinkRow } from "./project/projectCanvasSlice";

export type ProjectStoreState = ProjectShowSlice &
  ProjectLibrarySlice &
  ProjectSceneSlice &
  ProjectCanvasSlice &
  ProjectLocateSlice;

export const useProjectStore = create<ProjectStoreState>()((...a) => ({
  ...createShowSlice(...a),
  ...createLibrarySlice(...a),
  ...createSceneSlice(...a),
  ...createCanvasSlice(...a),
  ...createLocateSlice(...a),
}));
