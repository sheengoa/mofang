// 工程详情窗的类型契约（自 DetailWindow.tsx 拆出）：窗目标与操作面。
// 各详情分片与装配层都只认这份契约；UI 分片在同目录 detail*.tsx。
import type {
  EpisodeOverview,
  ImageBinding,
  ProjectCharacter,
  ProjectLocation,
  ProjectNodeLink,
  ProjectPrompt,
  ProjectProp,
  ProjectSegment,
} from "../../../../stores/projectStore";
import type { EntityPhKind, PendingLink, PromptPh, ScriptPh } from "./types";

/** 详情窗目标（Shell 的 detailFor 状态同构，B 阶段已接工具按钮）。
 *  info 的 nodeKey=来源画布节点 key（eph:<phid> / char:<id> 等）：有它
 *  「当前」视角才是节点选用形象集（可多选增删）；缺省（输入卡跳转/组）
 *  退化为只读的头像单卡。 */
export type DetailTarget =
  | { kind: "info"; group: EntityPhKind; sourceKey: string; nodeKey?: string }
  | { kind: "entityPh"; id: string; group: EntityPhKind }
  | { kind: "segment"; id: string }
  | { kind: "promptPh"; id: string }
  | { kind: "scriptPh"; key: string }
  | { kind: "output" };

export interface DetailWindowOps {
  libraryRoot: string;
  overview: EpisodeOverview | null;
  segments: ProjectSegment[];
  nodeLinks: ProjectNodeLink[];
  pendingLinks: PendingLink[];
  characters: ProjectCharacter[];
  locations: ProjectLocation[];
  props: ProjectProp[];
  prompts: ProjectPrompt[];
  promptPhs: PromptPh[];
  scriptPhs: ScriptPh[];
  /** 音色行：选择/清除（set_character_voice）。 */
  setVoice(id: string, voicePath: string): void;
  /** 设头像（参考图大图的「设为头像」）。 */
  setAvatar(character: ProjectCharacter, refPath: string): void;
  /** 三库参考图集整体覆写（详情窗添加/移除；kind: character|location|prop）。 */
  setReferences(kind: EntityPhKind, id: string, paths: string[]): void;
  /** 每图绑定（形象卡方案 A）：整体覆写三库 image_bindings（独立开关/音色/人设/提示词提交）。 */
  setImageBindings(kind: EntityPhKind, id: string, bindings: ImageBinding[]): void;
  /** 实体级默认人设/提示词（形象卡默认区编辑；保留各自其它字段落库）。 */
  saveProfile(kind: EntityPhKind, id: string, bio: string, prompt: string): void;
  /** 窗内跳转其它详情（输入卡点击展开：实体/组/片段窗互跳）。 */
  openDetail(target: DetailTarget): void;
  /** 节点选用形象集（nodeKey → 形象 path 列表，按集 localStorage）：
   *  「当前」视角的数据源——节点可多选形象，与库数据互不影响。 */
  nodeFaces: Record<string, string[]>;
  /** 节点选用形象：追加（当前视角添加形象点选即加）。 */
  addNodeFace(nodeKey: string, path: string): void;
  /** 节点选用形象：移出（不动库数据；头像不在此列，恒兜底显示）。 */
  removeNodeFace(nodeKey: string, path: string): void;
  /** 装入占位实体（关联到集 + 暂存线转正 + 占位移除）。 */
  loadEntity(ephId: string, kind: EntityPhKind, entityId: string): void;
  /** 移除片段输入（正式行/暂存线分派）。 */
  removeLink(row: { pending: boolean; fromKey: string; toSegment: string; toPort: string; ownerKey: string; rowId?: string }): void;
  /** 批量挂靠（多选实体逐条落 node_link）。 */
  attachEntities(segmentId: string, port: string, entities: Array<{ kind: EntityPhKind; id: string }>): void;
  /** 片段产出挂接：开素材选择浮层（限视频），选完由 Shell 收库并落
   *  setSegmentAsset——产出此前没有任何挂接入口（实测 P1-1，空态提示
   *  指向的「批量挂靠」只能挂实体输入）。 */
  openOutputPick(segmentId: string): void;
  /** 提示词纸片「选择/更换提示词」：开提示词库选浮层（详情窗保持打开，
   *  浮层叠加在其上，选完纸片内容经状态刷新）。 */
  openPromptPick(phKey: string): void;
  /** 剧本详情窗「挂接/更换剧本」：开文件选择浮层（详情窗保持打开）。 */
  openScriptPick(key: string): void;
  /** 返回目标：经输入卡跳入当前窗时为上一窗（头部显示返回键），否则
   *  null。跳转由 ops.openDetail 压栈、goBack 弹出。 */
  backTarget: DetailTarget | null;
  goBack(): void;
  onClose(): void;
}
