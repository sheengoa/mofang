// 工程节点详情窗（工程视图节点化 2026-11-05 阶段 D，方案 §D2-D5）：
// 对外出口与装配（Shell 按 detailFor 分派）。三段式骨架、类型契约与各
// 详情分片按主题拆在同目录 detail*.tsx——角色/场景/道具共用实体骨架
// （参考图网格 30/批懒加载 + 设头像 + 音色行[仅角色] + 人设 + 统计）；
// 片段=产出常显 + 输入按口分组折叠 + 批量挂靠 + 逐项移除；空白占位=
// 实体装入（选择即关联+暂存线转正+占位移除）。本文件只保留分派与再出口。
import { EntityDetail } from "./detailEntity";
import { EntityPhDetail, OutputDetail, PromptPhDetail, ScriptPhDetail } from "./detailPlaceholders";
import { SegmentDetail } from "./detailSegment";
import type { DetailTarget, DetailWindowOps } from "./detailTypes";

export type { DetailTarget, DetailWindowOps } from "./detailTypes";
export { DetailSection, DetailWindow } from "./detailShell";

/** 详情窗装配（Shell 按 detailFor 分派）。 */
export function ProjectDetailWindow({ target, ops }: { target: DetailTarget; ops: DetailWindowOps }) {
  if (target.kind === "segment") return <SegmentDetail segmentId={target.id} ops={ops} />;
  if (target.kind === "entityPh") return <EntityPhDetail id={target.id} group={target.group} ops={ops} />;
  if (target.kind === "promptPh") return <PromptPhDetail id={target.id} ops={ops} />;
  if (target.kind === "scriptPh") return <ScriptPhDetail phKey={target.key} ops={ops} />;
  if (target.kind === "output") return <OutputDetail ops={ops} />;
  return <EntityDetail group={target.group} sourceKey={target.sourceKey} nodeKey={target.nodeKey} ops={ops} />;
}
