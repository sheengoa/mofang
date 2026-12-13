// 工程画布节点集派生（自 projectProvider 拆出）：overview → 节点数组
// （镜头卡/资料/片段/成片/纸片/便签，节点 id 沿用旧画布 key，位置/尺寸
// 记忆层各归其主）。Shell useMemo 引用；数据 API 在 projectProvider.ts。
import type { CanvasNode } from "../../../../stores/canvasStore";
import { INFO_W, OUTPUT_W, SCRIPT_W, SEG_W } from "./layout";

import type { ProjectCanvasDataDeps } from "./projectProvider";
import { recordNode } from "./projectProvider";

/** overview 派生节点集（Shell useMemo 引用；响应式读的数组来源）。 */
export function buildProjectNodes(deps: ProjectCanvasDataDeps): CanvasNode[] {
  const {
    episodeId, segments, layout, infoNodes, pos, segPos, outputBox,
    nodeSizes, sizeOfNode, infoNodePos, entityPhs, promptPhs,
    notes, prompts, ephTitle, promptUntitled,
  } = deps;
  const list: CanvasNode[] = [];

  // 镜头卡（含素材网格；输出口图/视频随素材切换，metadata 带判定）。
  for (const card of layout.cards) {
    const p = pos.cards[card.shot.id] ?? { x: 0, y: 0 };
    const sz = sizeOfNode(card.key);
    list.push(
      recordNode(
        card.key,
        "shot",
        card.shot.description || "",
        p,
        sz?.w ?? card.w,
        nodeSizes[card.key]?.h ?? null,
        episodeId,
        { kind: "shot", shotId: card.shot.id, sceneId: card.sceneId, hasVideo: card.shot.assets.some((a) => a.kind === "video") },
      ),
    );
  }
  // 资料节点：单实体（char:/loc:/prop:）、组（grp:）、主剧本与剧本纸片。
  for (const info of infoNodes) {
    const type = info.kind === "script" ? "scriptPaper" : info.kind;
    list.push(
      recordNode(
        info.key,
        type,
        info.name,
        infoNodePos(info.key),
        sizeOfNode(info.key)?.w ?? info.w,
        nodeSizes[info.key]?.h ?? null,
        episodeId,
        // path 随 metadata 入节点记录：删除后 undo 恢复（scriptPaper 分支）
        // 才能带回文件关联；其余 info 节点 textPath 恒空、字段无感。
        { kind: info.kind, path: info.textPath },
      ),
    );
  }
  // 空白资料占位（角色/场景/道具，菜单创建）；entityId 非空 = 已装入
  // 的实例节点（同实体多节点）：标题/渲染体跟实体走，位置/key 不变。
  for (const ph of entityPhs) {
    const key = `eph:${ph.id}`;
    const entity = !ph.entityId
      ? undefined
      : ph.kind === "character"
        ? deps.overview?.characters.find((c) => c.id === ph.entityId)
        : ph.kind === "location"
          ? deps.overview?.locations.find((l) => l.id === ph.entityId)
          : deps.overview?.props.find((p) => p.id === ph.entityId);
    list.push(
      recordNode(
        key,
        ph.kind,
        entity?.name ?? ephTitle,
        infoNodePos(key),
        sizeOfNode(key)?.w ?? INFO_W,
        nodeSizes[key]?.h ?? null,
        episodeId,
        { kind: ph.kind },
      ),
    );
  }
  // 剧本纸片（含在 infoNodes：主剧本 + script:<phid> 纸片，键沿用旧层）。
  // 提示词纸片（多实例）。
  for (const ph of promptPhs) {
    const key = `prompt:${ph.id}`;
    const prompt = prompts.find((item) => item.id === ph.promptId);
    list.push(
      recordNode(
        key,
        "promptPaper",
        prompt ? prompt.title : promptUntitled,
        infoNodePos(key),
        sizeOfNode(key)?.w ?? SCRIPT_W,
        nodeSizes[key]?.h ?? null,
        episodeId,
        // promptId 随 metadata 入节点记录：删除后 undo 恢复（promptPaper
        // 分支）才能带回挂接的提示词。
        { kind: "prompt", promptId: ph.promptId },
      ),
    );
  }
  // 片段（默认位置未落 segPos 前不渲染——与旧渲染层一致）。
  segments.forEach((segment, index) => {
    const p = segPos[segment.id];
    if (!p) return;
    const key = `segment:${segment.id}`;
    list.push(
      recordNode(
        key,
        "segment",
        segment.note || `#${index + 1}`,
        p,
        sizeOfNode(key)?.w ?? SEG_W,
        nodeSizes[key]?.h ?? null,
        episodeId,
        { kind: "segment", segmentId: segment.id },
      ),
    );
  });
  // 成片输出节点（overview 存在即渲染）。
  if (outputBox) {
    list.push(
      recordNode(
        "output",
        "output",
        "",
        outputBox,
        sizeOfNode("output")?.w ?? OUTPUT_W,
        nodeSizes.output?.h ?? null,
        episodeId,
        { kind: "output" },
      ),
    );
  }
  // 便签（scope both，走自由画布 NoteBody；位置/文本按集 localStorage）。
  for (const note of notes) {
    const key = `note:${note.id}`;
    const over = nodeSizes[key];
    list.push(
      recordNode(
        key,
        "note",
        "",
        { x: note.x, y: note.y },
        over?.w ?? 220,
        over?.h ?? null,
        episodeId,
        { kind: "note", content: note.text },
      ),
    );
  }
  return list;
}

/** 工程数据源：逐方法映射 CanvasDataApi（方案 §1.3 语义表）。 */
