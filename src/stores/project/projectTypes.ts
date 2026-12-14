// 工程域实体类型（与后端 db/project/schema.rs 的表结构一一对应），自 projectStore
// 拆出：类型只描述「数据长什么样」，与 store 动作分文件。projectStore 对
// 这些名字做再出口，消费方继续从 projectStore 导入即可。
// 集状态机是领域事实：权威定义在 domain/projectView（含展示键映射），
// store 只消费（此前 store 自持定义、domain 反向 import，已归位）。
import type { ProjectEpisodeStatus } from "../../domain/projectView";

export type ResourceViewMode = "file" | "project";

export interface ProjectShow {
  id: string;
  name: string;
  note: string;
  episode_count: number;
  created_at: string;
  updated_at: string;
}

export interface ProjectEpisode {
  id: string;
  show_id: string;
  number: number;
  title: string;
  status: ProjectEpisodeStatus;
  script_path: string;
  character_ids: string[];
  location_ids: string[];
  prop_ids: string[];
  shot_count: number;
  done_shot_count: number;
  created_at: string;
  updated_at: string;
  /** 本集成片输出来源：素材 id 或 "shot:<id>"；null = 尚未连接。 */
  output_asset_id: string | null;
}

/** 每图绑定条目（形象卡方案 A）：一张形象图对应的一份数据（角色=音色+
 *  人设+提示词；场景=时段+描述+提示词；道具=描述+提示词；字段按类取用，
 *  落库统一透传）。空字段回退实体级默认列。 */
export interface ImageBinding {
  path: string;
  /** 形象名称（库选条目自动带入；独立可改，空回退实体名）。 */
  name: string;
  voice_path: string;
  bio: string;
  prompt: string;
  time_hint: string;
}

export interface ProjectCharacter {
  id: string;
  name: string;
  role_tag: string;
  bio: string;
  prompt: string;
  avatar_path: string;
  reference_paths: string;
  /** 音色文件（相对库根；空 = 未设置）。详情窗音色行选择/清除。 */
  voice_path?: string;
  /** 每图绑定（形象卡方案 A：[{path, voice_path, bio, prompt}]；未绑定/
   *  空字段回退实体级默认 voice_path/bio/prompt）。 */
  image_bindings?: string;
  episode_ref_count?: number;
  created_at: string;
  updated_at: string;
}

export interface ProjectLocation {
  id: string;
  name: string;
  int_ext: string;
  time_hint: string;
  bio: string;
  prompt: string;
  ref_path: string;
  /** 参考图集（JSON 数组；详情窗大图预览，素材天然多张无上限）。 */
  reference_paths?: string;
  /** 每图绑定（形象卡方案 A：[{path, voice_path, bio, prompt}]，角色用
   *  voice_path，场景/道具恒空；未绑定/空字段回退实体级默认）。 */
  image_bindings?: string;
  created_at: string;
  updated_at: string;
}

export interface ProjectProp {
  id: string;
  name: string;
  bio: string;
  prompt: string;
  ref_path: string;
  /** 参考图集（JSON 数组；详情窗大图预览，素材天然多张无上限）。 */
  reference_paths?: string;
  /** 每图绑定（形象卡方案 A：[{path, voice_path, bio, prompt}]，角色用
   *  voice_path，场景/道具恒空；未绑定/空字段回退实体级默认）。 */
  image_bindings?: string;
  created_at: string;
  updated_at: string;
}

export interface ProjectAsset {
  id: string;
  file_path: string;
  kind: string;
  name: string;
  shot_id: string;
  episode_id: string;
  gen_from_asset: string;
  gen_from_prompt: string;
  gen_params: string;
  audio_role: string;
  /** 文件是否已不在当前资源库根下（overview 命令逐档案检测）。 */
  missing: boolean;
  /** 工程画布摆放坐标（世界像素；null = 未摆放过，画布自动布局）。 */
  canvas_x: number | null;
  canvas_y: number | null;
  canvas_w: number | null;
  created_at: string;
  updated_at: string;
}

export interface ProjectShot {
  id: string;
  scene_id: string;
  episode_id: string;
  description: string;
  dialogue: string;
  status: string;
  camera: string;
  duration: string;
  character_ids: string[];
  prop_ids: string[];
  assets: ProjectAsset[];
  /** 画布上空镜头卡坐标（有素材的镜头以素材节点上的标签表达归属）。 */
  canvas_x: number | null;
  canvas_y: number | null;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface ProjectScene {
  id: string;
  episode_id: string;
  location_id: string;
  heading: string;
  note: string;
  shot_count: number;
  location: ProjectLocation | null;
  shots: ProjectShot[];
  /** 画布分组框位置（世界像素；尺寸由成员包围盒动态推导）。 */
  canvas_x: number | null;
  canvas_y: number | null;
  sort_order: number;
  created_at: string;
  updated_at: string;
}

export interface ProjectPrompt {
  id: string;
  title: string;
  content: string;
  category: string;
  file_path: string;
  created_at: string;
  updated_at: string;
}

/** 工程侧可打开的全局面板（三库 + 提示词库）。 */
export type ProjectPanelKind = "characters" | "locations" | "props" | "prompts";

export interface ProjectLibraryPanelState {
  kind: ProjectPanelKind;
  mode: "browse" | "pick";
}

export interface ProjectSearchItem {
  kind: "show" | "episode" | "character" | "location" | "prop" | "prompt";
  id: string;
  title: string | null;
  show_id?: string | null;
  content?: string | null;
}

/** 工程画布的手动工作流连线（生成链由 gen_from_asset 推导，不入库）。 */
export interface ProjectAssetLink {
  id: string;
  from_asset: string;
  to_asset: string;
  label: string;
}

/** 片段（AI 分段生成的视频分段），按 sort_order 拼接成本集成片。 */
export interface ProjectSegment {
  id: string;
  episode_id: string;
  asset_id: string | null;
  sort_order: number;
  note: string;
  canvas_x: number | null;
  canvas_y: number | null;
  created_at: string;
  updated_at: string;
  /** 产出视频素材整对象（后端带出，未挂产出时缺省）。 */
  asset?: ProjectAsset & { missing?: boolean };
}

/** 片段输入口连线：来源跨库资料/剧本/素材/另一片段/镜头。to_port 沿用
 *  历史：script=剧本口，prompt=提示词口（新增）。 */
export interface ProjectNodeLink {
  id: string;
  from_kind: "asset" | "character" | "location" | "prop" | "script" | "segment" | "shot";
  from_id: string;
  to_segment: string;
  to_port: "character" | "location" | "prop" | "prompt" | "script" | "other";
  /** 发出节点身份（grp:<组id>）：资料组的线归属。空串 = 非组来源。
   *  同一实体可被多个组认领（跨片段复用），删组线/找组口按此精确匹配。 */
  owner_key?: string;
}

export interface EpisodeOverview {
  episode: ProjectEpisode;
  characters: ProjectCharacter[];
  locations: ProjectLocation[];
  props: ProjectProp[];
  scenes: ProjectScene[];
  loose_assets: ProjectAsset[];
  links: ProjectAssetLink[];
  segments: ProjectSegment[];
  node_links: ProjectNodeLink[];
}
