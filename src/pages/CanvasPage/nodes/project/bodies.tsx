import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Icons } from "../../../../components/Icons";
import { MediaRefLightbox, type MediaRefPreview } from "../../../../components/MediaRefLightbox";
import type { CanvasNode } from "../../../../stores/canvasStore";
import { joinLibraryPath, characterAvatarInitial } from "../../../../domain/projectView";
import { ResourceFileImage, ResourceImage, ResourceVideoPoster } from "../../../../components/ResourceMedia";
import type { EntityPhKind } from "../../../ResourcePage/projectView/canvas/types";
import { TextPaperBody } from "../../../ResourcePage/projectView/canvas/TextPaperBody";
import { useProjectCanvas } from "./projectContext";
import { NodeHint } from "../NodeHint";
import { WheelGate } from "../WheelGate";
import type { NodeProps } from "../types";

// 工程节点内容层（工程视图节点化 2026-11-05 阶段 B）：八类节点的渲染体
// 与工具钮——自旧 ShotCards/InfoNodesLayer/EntityPhNodes/PromptPhNodes/
// SegmentNodes/OutputNode 移植，props 全部换 ctx（useProjectCanvas）。
// 纯组件模块（def 与渲染体分文件，对齐自由画布 genImage/GenImageBody
// 惯例，满足 react-refresh 组件文件纯组件导出约定）。

type EntityLike = { id: string; name: string; avatar_path?: string; ref_path?: string; reference_paths?: string; image_bindings?: string };

/** 实体解析（集关联为主、全局库兜底——与组自愈规则同源）。 */
function entityOf(ctx: ReturnType<typeof useProjectCanvas>, kind: EntityPhKind, id: string): EntityLike | undefined {
  const episodeList =
    kind === "character" ? ctx.castCharacters : kind === "location" ? ctx.episodeLocations : ctx.episodeProps;
  const globalList = kind === "character" ? ctx.characters : kind === "location" ? ctx.locations : ctx.props;
  return (episodeList.find((e) => e.id === id) ?? globalList.find((e) => e.id === id)) as EntityLike | undefined;
}

/** JSON 数组安全解析（非法/缺省按空，与详情窗 parseRefs 同口径）。 */
function parseRefs(raw: string | undefined): string[] {
  try {
    const list = JSON.parse(raw ?? "[]") as unknown;
    return Array.isArray(list) ? list.filter((p): p is string => typeof p === "string") : [];
  } catch {
    return [];
  }
}

/** 形象绑定图的 path 列表（image_bindings：[{path,...}]，非法按空）。 */
function parseBindingPaths(raw: string | undefined): string[] {
  try {
    const parsed = JSON.parse(raw ?? "[]") as unknown;
    if (!Array.isArray(parsed)) return [];
    const paths: string[] = [];
    for (const item of parsed) {
      const p = (item as { path?: unknown } | null)?.path;
      if (item && typeof item === "object" && typeof p === "string") paths.push(p);
    }
    return paths;
  } catch {
    return [];
  }
}

/** 节点照片清单（堆叠预览数据源，用户定案「不论哪种挂图方式都成堆」）：
 *  全源合并去重——① 节点挂载集（当前视角多选，首张即预览主图，「跟随挂
 *  的图走，只改这一个节点」）；② 实体主图/头像；③ 参考图集
 *  （reference_paths）；④ 形象绑定图（image_bindings）。任一来源有图即
 *  进堆，单一来源只挂一张也能被其余来源补成沓。 */
function nodePhotoStackOf(ctx: ReturnType<typeof useProjectCanvas>, nodeKey: string, kind: EntityPhKind, entity: EntityLike | undefined): string[] {
  const photos: string[] = [];
  const push = (path: string | undefined | null) => {
    if (path && !photos.includes(path)) photos.push(path);
  };
  (ctx.nodeFaces?.[nodeKey] ?? []).forEach(push);
  if (entity) {
    push(kind === "character" ? entity.avatar_path : entity.ref_path);
    parseRefs(entity.reference_paths).forEach(push);
    parseBindingPaths(entity.image_bindings).forEach(push);
  }
  return photos;
}

/** 实体照片堆叠卡（用户定案 R2「一沓照片 + 张数徽标」）：主卡 contain
 *  完整展示（虚影铺底同既有口径），后层与主卡同大、从右缘逐级探出窄
 *  竖边（相纸描边 + 层间投影，最多露 2 张），右下角张数徽标。无图 =
 *  类型色淡底首字占位（同一卡片形态）。 */
function PhotoDeck({ name, photos }: { name: string; photos: string[] }) {
  const { t } = useTranslation();
  const libraryRoot = useProjectCanvas().libraryRoot;
  const [main, ...rest] = photos;
  return (
    <div className={`pc-photo${rest.length > 0 ? " has-stack" : ""}`}>
      {rest.slice(0, 2).map((path, index) => (
        <span key={path} className={`pc-photo-layer l${index + 1}`}>
          <ResourceImage path={joinLibraryPath(libraryRoot, path)} alt="" className="pc-photo-img" />
        </span>
      ))}
      <div className={`pc-photo-main${main ? "" : " pc-photo-empty"}`}>
        {main ? (
          <>
            <ResourceImage path={joinLibraryPath(libraryRoot, main)} alt="" className="pc-photo-ghost" />
            <ResourceImage path={joinLibraryPath(libraryRoot, main)} alt={name} className="pc-photo-img" />
          </>
        ) : (
          <>
            <span className="pc-photo-init">{characterAvatarInitial(name)}</span>
            <span className="pc-photo-sub">{t("project.canvas.noRefImage")}</span>
          </>
        )}
      </div>
      {rest.length > 0 && (
        <span className="pc-photo-count" title={t("project.canvas.photoCount", { count: photos.length })}>
          {Icons.image}
          {photos.length}
        </span>
      )}
    </div>
  );
}

// ── 资料节点（角色/场景/道具）：占位 / 单实体 / 组照片堆放三形态 ──

export function EntityBody({ node }: NodeProps) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  const key = node.id;
  const kind = node.type as EntityPhKind;

  // 占位/实例：菜单创建后未加载实体的画布占位，双击从详情窗加载（阶段 D）。
  // entityId 非空 = 已装入的实例节点（同实体多节点）：渲染体与单实体
  // 节点同款，key/位置不变——占位原地变成实体节点，绝不消失不合并。
  if (key.startsWith("eph:")) {
    const ph = ctx.entityPhs.find((p) => p.id === key.slice(4));
    const loadedId = ph?.entityId;
    if (loadedId) {
      const entity = entityOf(ctx, kind, loadedId);
      return (
        <div className="pc-info-body">
          <PhotoDeck name={entity?.name ?? node.title} photos={nodePhotoStackOf(ctx, key, kind, entity)} />
        </div>
      );
    }
    return (
      <div className="pc-info-body pc-eph-body">
        {kind === "character" ? Icons.clipboard : kind === "location" ? Icons.resources : Icons.star}
        <span>{t("project.canvas.ephHint")}</span>
      </div>
    );
  }

  // 组节点：照片堆放——首位成员大图在上，其余成员图右缘探边（同一
  // 「一沓照片」语言），徽标计有图成员数。
  if (key.startsWith("grp:")) {
    const members = (ctx.infoGroups.find((g) => `grp:${g.id}` === key)?.members ?? [])
      .map((id) => {
        const entity = entityOf(ctx, kind, id);
        if (!entity) return null;
        const ref = kind === "character" ? entity.avatar_path : entity.ref_path;
        return { id, name: entity.name, ref };
      })
      .filter((m): m is { id: string; name: string; ref: string } => m !== null);
    const main = members[0];
    if (!main) return null;
    const photos = members.map((m) => m.ref).filter((p): p is string => !!p);
    return (
      <div className="pc-info-body">
        <PhotoDeck name={main.name} photos={photos} />
      </div>
    );
  }

  // 单实体：集关联默认节点（参考图 = 角色头像 / 场景道具参考图）。
  const id = key.slice(key.indexOf(":") + 1);
  const entity = entityOf(ctx, kind, id);
  return (
    <div className="pc-info-body">
      <PhotoDeck name={entity?.name ?? node.title} photos={nodePhotoStackOf(ctx, key, kind, entity)} />
    </div>
  );
}

/** 资料节点查看工具：空白占位开实体加载详情；已装实例/单实体/组开节点详情。 */
export function EntityViewTool({ node }: { node: CanvasNode }) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  return (
    <NodeHint text={t("project.canvas.view")}>
      <button
        type="button"
        onPointerDown={(e) => e.stopPropagation()}
        onClick={() => {
          if (node.id.startsWith("eph:")) {
            const loadedId = ctx.entityPhs.find((p) => p.id === node.id.slice(4))?.entityId;
            if (loadedId) {
              const k = node.type as EntityPhKind;
              ctx.setDetailFor({ kind: "info", group: k, sourceKey: `${k === "character" ? "char" : k === "location" ? "loc" : "prop"}:${loadedId}`, nodeKey: node.id });
            } else {
              ctx.setDetailFor({ kind: "entityPh", id: node.id.slice(4), group: node.type as EntityPhKind });
            }
          } else {
            ctx.setDetailFor({ kind: "info", group: node.type as EntityPhKind, sourceKey: node.id, nodeKey: node.id.startsWith("grp:") ? undefined : node.id });
          }
        }}
      >
        {Icons.expand}
      </button>
    </NodeHint>
  );
}

// ── 镜头卡（自绘头栏：序号 + 描述 + 对白 + 素材网格） ──

export function ShotBody({ node }: NodeProps) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  const card = ctx.layout.cards.find((c) => c.key === node.id);
  if (!card) return null;
  const shot = card.shot;
  const resized = node.height != null;
  return (
    <>
      <div className="pc-shot-head">
        <span className="pc-shot-no">{ctx.shotNoOf(card.sceneId, shot.id)}</span>
        <b className="pc-shot-desc">{shot.description || t("project.shot.untitled")}</b>
        {shot.dialogue && <i className="pc-shot-dialogue">{shot.dialogue}</i>}
      </div>
      {shot.assets.length > 0 ? (
        <div className="pc-shot-grid">
          {card.assets.map(({ asset, w, h }) => {
            const mediaPath = joinLibraryPath(ctx.libraryRoot, asset.file_path);
            return (
              <button
                key={asset.id}
                type="button"
                className={`pc-shot-asset-thumb${asset.missing ? " is-missing" : ""}`}
                data-asset={asset.id}
                style={resized ? undefined : { width: w, height: h }}
                title={asset.missing ? `${t("project.asset.fileMissing")} · ${asset.file_path}` : asset.name}
              >
                {asset.missing ? (
                  <span className="pc-thumb-miss">
                    {Icons.image}
                    {t("project.asset.fileMissing")}
                  </span>
                ) : asset.kind === "image" ? (
                  <ResourceFileImage path={mediaPath} alt={asset.name} version={asset.updated_at} className="pc-thumb-img" />
                ) : asset.kind === "video" ? (
                  <>
                    <ResourceVideoPoster path={mediaPath} version={asset.updated_at} fallbackLabel={asset.name || asset.file_path} />
                    <span className="pc-thumb-play">{Icons.play}</span>
                  </>
                ) : (
                  <span className="pc-thumb-text">
                    {Icons.file}
                    {asset.name || asset.file_path}
                  </span>
                )}
              </button>
            );
          })}
        </div>
      ) : (
        <div className="pc-shot-empty">
          {Icons.link}
          {t("project.canvas.shotEmpty")}
        </div>
      )}
    </>
  );
}

/** 镜头卡挂素材 / 编辑（删除走壳默认钮 → deleteShot）。 */
export function ShotTools({ node }: { node: CanvasNode }) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  const shotId = node.id.slice(5);
  const shot = ctx.scenes.flatMap((s) => s.shots).find((item) => item.id === shotId);
  return (
    <>
      <NodeHint text={t("project.asset.link")}>
        <button type="button" onPointerDown={(e) => e.stopPropagation()} onClick={() => ctx.onPickForShot(shotId)}>
          {Icons.file}
        </button>
      </NodeHint>
      <NodeHint text={t("common.edit")}>
        <button
          type="button"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={() => shot && ctx.setShotForm({ id: shot.id, sceneId: shot.scene_id, description: shot.description, dialogue: shot.dialogue })}
        >
          {Icons.edit}
        </button>
      </NodeHint>
    </>
  );
}

// ── 片段（六输入口 + 产出视频） ──

export function SegmentBody({ node }: NodeProps) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  const [preview, setPreview] = useState<MediaRefPreview | null>(null);
  const segmentId = node.id.slice(8);
  const index = ctx.segments.findIndex((s) => s.id === segmentId);
  const segment = ctx.segments[index];
  const asset = segment?.asset;
  if (!segment) return null;
  return asset ? (
    <>
      <div
        className={`pc-seg-thumb${asset.missing ? " is-missing" : ""}`}
        title={asset.missing ? t("project.asset.fileMissing") : asset.name}
        data-asset={asset.id}
      >
        <ResourceVideoPoster
          path={joinLibraryPath(ctx.libraryRoot, asset.file_path)}
          version={asset.updated_at}
          fallbackLabel={asset.name || asset.file_path}
        />
        {/* 播放钮独立于封面（用户定案「双击进详情，点击视频播放」）：
            单击徽标 = 灯箱播放；封面其他区域不响应单击，双击仍由节点
            壳接去片段详情窗——徽标吞掉 pointerdown 与 dblclick，两个
            手势互不惊动。 */}
        <button
          type="button"
          className="pc-thumb-play"
          aria-label={t("project.canvas.playOutput")}
          disabled={asset.missing}
          onPointerDown={(event) => event.stopPropagation()}
          onDoubleClick={(event) => event.stopPropagation()}
          onClick={(event) => {
            event.stopPropagation();
            setPreview({ kind: "video", path: joinLibraryPath(ctx.libraryRoot, asset.file_path), name: asset.name || asset.file_path });
          }}
        >
          {Icons.play}
        </button>
      </div>
      <MediaRefLightbox preview={preview} onClose={() => setPreview(null)} />
    </>
  ) : (
    <div className="pc-seg-empty">
      {Icons.link}
      {t("project.canvas.segEmpty")}
    </div>
  );
}

/** 片段上移/下移/挂靠（删除走壳默认钮 → removeSegment）。 */
export function SegmentTools({ node }: { node: CanvasNode }) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  const segmentId = node.id.slice(8);
  return (
    <>
      <NodeHint text={t("project.canvas.segMoveUp")}>
        <button type="button" onPointerDown={(e) => e.stopPropagation()} onClick={() => ctx.moveSegment(segmentId, -1)}>
          {Icons.chevronUp}
        </button>
      </NodeHint>
      <NodeHint text={t("project.canvas.segMoveDown")}>
        <button type="button" onPointerDown={(e) => e.stopPropagation()} onClick={() => ctx.moveSegment(segmentId, 1)}>
          {Icons.chevronDown}
        </button>
      </NodeHint>
      <NodeHint text={t("project.canvas.segAttach")}>
        <button
          type="button"
          onPointerDown={(e) => e.stopPropagation()}
          onClick={() => ctx.setDetailFor({ kind: "segment", id: segmentId })}
        >
          {Icons.file}
        </button>
      </NodeHint>
    </>
  );
}

// ── 剧本纸片（主剧本 + 画布纸片共用） ──

export function ScriptPaperBody({ node }: NodeProps) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  const key = node.id;
  // 主剧本：路径来自集；纸片：路径来自 scriptPhs。
  const textPath = key === "script" ? (ctx.overview?.episode.script_path ?? "") : (ctx.scriptPhs.find((ph) => `script:${ph.id}` === key)?.path ?? "");
  if (textPath) {
    // WheelGate 充当纸片盒：盒自身滚动（滚动条贴盒边），滚轮 = 滚正文
    // 不缩放画布。
    return (
      <WheelGate className="pc-info-script">
        <TextPaperBody path={joinLibraryPath(ctx.libraryRoot, textPath)} />
      </WheelGate>
    );
  }
  return (
    <div className="pc-info-body pc-eph-body">
      {Icons.file}
      <span>{t("project.canvas.scriptEmpty")}</span>
    </div>
  );
}

// ── 提示词纸片 ──

export function PromptPaperBody({ node }: NodeProps) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  const ph = ctx.promptPhs.find((item) => `prompt:${item.id}` === node.id);
  if (!ph) return null;
  const prompt = ctx.prompts.find((item) => item.id === ph.promptId);
  if (prompt) {
    // WheelGate 充当正文盒：滚轮 = 上下滚动全文，滚到底不带动画布缩放。
    return <WheelGate className="pc-prompt-text">{prompt.content}</WheelGate>;
  }
  return (
    <div className="pc-info-body pc-eph-body">
      {Icons.file}
      <span>{t("project.canvas.promptEmpty")}</span>
    </div>
  );
}

/** 提示词纸片查看：已填充开详情 / 空纸片开库选。 */
export function PromptPaperTools({ node }: { node: CanvasNode }) {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  const phId = node.id.slice(7);
  const ph = ctx.promptPhs.find((item) => item.id === phId);
  return (
    <NodeHint text={t("project.canvas.view")}>
      <button
        type="button"
        onPointerDown={(e) => e.stopPropagation()}
        onClick={() => {
          if (!ph) return;
          if (!ph.promptId) {
            ctx.setPromptPickTarget(node.id);
            ctx.setPromptPickOpen(true);
          } else {
            ctx.setDetailFor({ kind: "promptPh", id: phId });
          }
        }}
      >
        {Icons.expand}
      </button>
    </NodeHint>
  );
}

// ── 成片输出 ──

export function OutputBody() {
  const ctx = useProjectCanvas();
  const { t } = useTranslation();
  return (
    <div className="pc-outnode-body">
      <span className="pc-outnode-icon">{Icons.clapperboard}</span>
      <small>
        {ctx.segments.length > 0
          ? t("project.canvas.outputSummary", { count: ctx.segments.length })
          : (ctx.outputSourceLabel ?? t("project.canvas.outputEmpty"))}
      </small>
    </div>
  );
}
