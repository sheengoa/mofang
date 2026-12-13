// 实体详情体（自 DetailWindow.tsx 拆出）：角色/场景/道具共用骨架——
// 当前/全部双视角（用户定案恢复）、节点选用形象集可多选增删、全部视角
// 全窗唯一归并 + 图级标注（引用节点/跨实体归属）、默认区人设、统计；
// 目标失联守卫（库侧删除实体即自动关窗）。
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { Icons } from "../../../../components/Icons";
import type { ImageBinding, ProjectCharacter, ProjectLocation, ProjectProp } from "../../../../stores/projectStore";
// 音频选取白名单与画布媒体节点同源（此前手写 wav/mp3/flac/ogg 四项，
// 已与共享清单漂移——m4a/aac/opus 在画布可载、此处对话框却筛掉）。
import { AUDIO_EXTS } from "../../../CanvasPage/nodes/exts";

/** 参考图懒加载分页大小（滚到底自动续 30/批，方案 §D3）。 */
const REF_PAGE = 30;
import ProjectLibraryPanel from "../ProjectLibraryPanel";
import type { EntityPhKind } from "./types";
import type { DetailWindowOps } from "./detailTypes";
import { DetailSection, DetailWindow } from "./detailShell";
import { DefaultProfileFields, FaceCard, VoiceRow } from "./detailFaces";
import { addPickedFace, entityBindings, entityFacePaths, entityRefPaths, facelessIds } from "./detailEntityData";

/** 实体详情体（角色/场景/道具）：形象分组卡（一图 = 音色[角色]/人设/
 *  提示词同框，方案 A）+ 默认区（未绑定形象的兜底值）+ 统计。
 *  nodeKey=来源画布节点：有则「当前」=节点选用形象集（可多选增删，
 *  与库互不影响），无则退化为头像单卡只读。 */
export function EntityDetail({ group, sourceKey, nodeKey, ops }: { group: EntityPhKind; sourceKey: string; nodeKey?: string; ops: DetailWindowOps }) {
  const { t } = useTranslation();
  const { overview, characters, locations, props, onClose } = ops;
  const entityId = useMemo(() => sourceKey.startsWith("grp:")
    ? (overview?.node_links ?? []).find((l) => l.owner_key === sourceKey)?.from_id ?? ""
    : sourceKey.slice(sourceKey.indexOf(":") + 1), [sourceKey, overview]);
  const entity: ProjectCharacter | ProjectLocation | ProjectProp | undefined =
    group === "character" ? characters.find((c) => c.id === entityId)
      : group === "location" ? locations.find((l) => l.id === entityId)
        : props.find((p) => p.id === entityId);
  // 目标失联守卫（实测 P2-3）：库侧删除实体后，已打开的详情窗不再渲染
  // 成「角色 ·」无名空壳（共 0 张 + 挂空态，钉底钮还在）——实体查不到
  // 即自动关窗。组来源（grp:）例外：它按本集挂接解析成员，窗有效性不
  // 系于单个实体。
  const isGroupSource = sourceKey.startsWith("grp:");
  useEffect(() => {
    if (!isGroupSource && !entity) onClose();
  }, [isGroupSource, entity, onClose]);
  const name = entity?.name ?? "";
  // 参考图集（三库统一）：reference_paths JSON 数组为主，场景/道具的旧
  // 单张 ref_path 并入展示（素材天然多张无上限，用户反馈）。头像排首位
  // 仅作形象展示（不可移除），计数与实际展示一致。
  const refPaths = useMemo(() => (entity ? entityRefPaths(group, entity) : []), [entity, group]);
  const voice = group === "character" ? ((entity as ProjectCharacter | undefined)?.voice_path ?? "") : "";
  // 展示列表 = 参考图 + 形象头像（头像排首位）——详情窗是预览窗，已有
  // 形象必须直接可见，计数与实际展示一致（用户反馈「共 0 张」下却有图）。
  const avatarPath = group === "character" ? ((entity as ProjectCharacter | undefined)?.avatar_path ?? "") : "";
  // 每图绑定（形象卡方案 A，用户定案「一张图片对应一份数据」）：path →
  // 独立值；未绑定 path 或字段为空 = 跟随实体级默认。
  const bindingsMap = useMemo(() => (entity ? entityBindings(entity) : {}), [entity]);
  // 绑定提交：以全量图集顺序重建列表（该形象 null = 移除条目回跟随），
  // 整体覆写 image_bindings（失焦时才走，图集解析开销可忽略）。
  const commitBinding = (facePath: string, next: ImageBinding | null) => {
    if (!entity) return;
    const list = entityFacePaths(group, entity).flatMap((p) => {
      if (p === facePath) return next ? [next] : [];
      const b = bindingsMap[p];
      return b ? [b] : [];
    });
    ops.setImageBindings(group, entityId, list);
  };
  // 形象卡音色操作目标：跟随默认→实体级 setVoice；独立→该绑定条目。
  const pickVoiceFor = (facePath: string, binding: ImageBinding | null) => {
    void (async () => {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        const picked = await invoke<{ path: string }>("canvas_pick_media_file", { extensions: [...AUDIO_EXTS] });
        if (binding) commitBinding(facePath, { ...binding, voice_path: picked.path });
        else ops.setVoice(entityId, picked.path);
      } catch {
        // 用户取消或 mock 环境无后端：静默。
      }
    })();
  };
  const clearVoiceFor = (facePath: string, binding: ImageBinding | null) => {
    if (binding) commitBinding(facePath, { ...binding, voice_path: "" });
    else ops.setVoice(entityId, "");
  };
  const defProfile = {
    voice_path: voice,
    bio: entity?.bio ?? "",
    prompt: (entity as { prompt?: string } | undefined)?.prompt ?? "",
    time_hint: group === "location" ? ((entity as ProjectLocation | undefined)?.time_hint ?? "") : "",
  };
  // 视角切换（恢复旧详情窗的 当前/全部 双钮，用户定案）：当前=本节点
  // 选用的形象集（头像/主图恒兜底首张 + 节点多选追加，添加就显示在
  // 当前里，不切视角）；全部=本集挂接的该类全部实体分组陈列（可跨实
  // 体直接改形象数据）。默认当前——双击节点即看节点所用；换实体重置。
  const [scope, setScope] = useState<"current" | "all">("current");
  useEffect(() => setScope("current"), [entityId, group]);
  const nodePath = group === "character" ? avatarPath : ((entity as ProjectLocation | ProjectProp | undefined)?.ref_path ?? "");
  // 节点挂载的形象集（用户定案「库是全局的，节点只是挂载」）：来源是
  // 标准库面板挑的条目形象图，与该角色自己的形象列表解耦——不做实体
  // 形象集过滤（挂的图可以来自库里任何条目）；无来源节点（输入卡跳转
  // /组）为空。
  const nodeFaceList = useMemo(() => (nodeKey ? ops.nodeFaces[nodeKey] ?? [] : []), [nodeKey, ops.nodeFaces]);
  const nodeViewPaths = scope === "current"
    ? (nodePath ? [nodePath, ...nodeFaceList.filter((p) => p !== nodePath)] : nodeFaceList)
    : [];
  // 库面板里已挂到本节点的条目（含兜底显示的头像/主图自身条目）——面板
  // 标「已关联」禁点，防重复挂。
  const linkedEntryIds = useMemo(() => {
    const mounted = new Set(nodeFaceList);
    if (nodePath) mounted.add(nodePath);
    const lib = group === "character" ? ops.characters : group === "location" ? ops.locations : ops.props;
    return lib
      .filter((e) => {
        const img = group === "character" ? (e as ProjectCharacter).avatar_path : (e as ProjectLocation | ProjectProp).ref_path;
        return !!img && mounted.has(img);
      })
      .map((e) => e.id);
  }, [nodeFaceList, nodePath, group, ops.characters, ops.locations, ops.props]);
  // 本集该类实体（全部视角数据源）：本集 node_links 收集去重；当前实体
  // 恒排首位（不在本集挂接里也兜底并入，自己的形象集始终可见）。
  const episodeEntities = useMemo(() => {
    const ids: string[] = [entityId];
    for (const l of ops.nodeLinks ?? []) {
      if (l.from_kind === group && l.from_id !== entityId && !ids.includes(l.from_id)) ids.push(l.from_id);
    }
    const lib = group === "character" ? ops.characters : group === "location" ? ops.locations : ops.props;
    return ids
      .map((id) => lib.find((e) => e.id === id))
      .filter((e): e is ProjectCharacter | ProjectLocation | ProjectProp => !!e);
  }, [ops.nodeLinks, ops.characters, ops.locations, ops.props, group, entityId]);
  const { nodeFaces } = ops;
  // 全窗唯一归并（用户定案「全部里不能存在重复，标注引用节点就行」）：
  // 同一张图整个「全部」只在首个含它的实体组陈列一次（组内重复的脏数据
  // 一并消除），后续组跳过；卡上标注引用节点数与跨实体归属。只动展示，
  // 库数据（reference_paths）不重写。
  const allScopeGroups = useMemo(() => {
    if (scope !== "all") return [];
    const claimed = new Set<string>();
    return episodeEntities.map((entity) => {
      const all = entityFacePaths(group, entity);
      const visible = [...new Set(all)].filter((p) => !claimed.has(p));
      for (const p of all) claimed.add(p);
      return visible;
    });
  }, [scope, group, episodeEntities]);
  // 图级标注数据：path → 含它的实体名（按组序，首个 = 归并组）；path →
  // 本集挂载它的节点 key（nodeFaces 全集扫描，挂载与实体解耦——引用判定
  // 只看图有没有挂在节点上）。
  const faceMeta = useMemo(() => {
    if (scope !== "all") return null;
    const owners = new Map<string, string[]>();
    for (const e of episodeEntities) {
      // 同一实体的列表可能含重复条目（脏数据），归属名单一个实体只记一次。
      const seen = new Set<string>();
      for (const p of entityFacePaths(group, e)) {
        if (seen.has(p)) continue;
        seen.add(p);
        const list = owners.get(p);
        if (list) list.push(e.name);
        else owners.set(p, [e.name]);
      }
    }
    const refs = new Map<string, string[]>();
    for (const [key, paths] of Object.entries(nodeFaces ?? {})) {
      for (const p of paths) {
        const list = refs.get(p);
        if (list) list.push(key);
        else refs.set(p, [key]);
      }
    }
    return { owners, refs };
  }, [scope, group, episodeEntities, nodeFaces]);
  // 段头计数随视角：当前=本节点那张（1/0）；全部=归并去重后的陈列总数
  // （与实际卡片数一致，不是各实体图集的原始累加）。
  const shownCount = scope === "current"
    ? nodeViewPaths.length
    : allScopeGroups.reduce((sum, paths) => sum + paths.length, 0);
  // 参考图管理：添加（弹对应库面板选条目，用户定案——库条目自带名称/人
  // 设/提示词/音色，选入即成该形象的独立绑定，不弹原始文件框）与逐张移
  // 除；参考图集整体覆写 reference_paths，选条目的绑定落 image_bindings。
  const [pickerOpen, setPickerOpen] = useState(false);
  const removeRef = (refPath: string) => {
    ops.setReferences(group, entityId, refPaths.filter((p) => p !== refPath));
  };
  const linkedSegments = (ops.nodeLinks ?? []).filter(
    (l) => l.from_kind === group && l.from_id === entityId,
  );
  const kindLabel = t(
    group === "character" ? "project.canvas.typeCharacter"
      : group === "location" ? "project.canvas.typeLocation"
        : "project.canvas.typeProp",
  );
  const accent = group === "character" ? "#f472b6" : group === "location" ? "#34d399" : "#fbbf24";
  return (
    <DetailWindow
      title={<><span className="pdetail-kind-label">{kindLabel}</span> · {name}</>}
      accent={accent}
      onClose={onClose}
      back={ops.backTarget ? { onBack: ops.goBack } : undefined}
    >
      <DetailSection
        label={scope === "all" ? t("project.detail.episodeFaces", { kind: kindLabel }) : t("project.detail.faces")}
        count={t("project.detail.refCount", { n: shownCount })}
        extra={(
          <span className="pdetail-sec-tools">
            <div className="pdetail-seg" role="group">
              <button
                type="button"
                className={`pdetail-seg-btn${scope === "current" ? " is-active" : ""}`}
                onClick={() => setScope("current")}
              >
                {t("project.detail.scopeCurrent")}
              </button>
              <button
                type="button"
                className={`pdetail-seg-btn${scope === "all" ? " is-active" : ""}`}
                onClick={() => setScope("all")}
              >
                {t("project.detail.scopeAll")}
              </button>
            </div>
            {scope === "current" && nodeKey && (
              <button type="button" className="pdetail-ref-add" onClick={() => setPickerOpen(true)}>
                {Icons.add}{t("project.detail.refAdd")}
              </button>
            )}
          </span>
        )}
      >
        {scope === "current" ? (
          <div className="pdetail-facelist">
            {nodeViewPaths.length === 0 && (
              <div className="pdetail-empty">{t("project.detail.empty")}</div>
            )}
            {faceCardsOf({
              paths: nodeViewPaths, group, avatarPath, bindingsMap, defProfile,
              entityName: name, refPaths, libraryRoot: ops.libraryRoot,
              fallbackPath: nodePath || undefined,
              entity: entity as ProjectCharacter | ProjectLocation | ProjectProp,
              commit: commitBinding, pickVoice: pickVoiceFor, clearVoice: clearVoiceFor, remove: removeRef,
              setAvatar: (p) => entity && ops.setAvatar(entity as ProjectCharacter, p),
              nodeRemove: nodeKey ? (p) => ops.removeNodeFace(nodeKey, p) : undefined,
              hideRemove: true,
            })}
          </div>
        ) : (
          <div className="pdetail-facegroups">
            <p className="pdetail-note">{t("project.detail.episodeFacesHint")}</p>
            {episodeEntities.map((e, i) => (
              <EntityFaceGroup
                key={e.id}
                group={group}
                entity={e}
                visiblePaths={allScopeGroups[i] ?? []}
                faceMeta={faceMeta}
                ops={ops}
              />
            ))}
          </div>
        )}
      </DetailSection>
      {pickerOpen && nodeKey && (
        <ProjectLibraryPanel
          kind={group === "character" ? "characters" : group === "location" ? "locations" : "props"}
          mode="pick"
          pickTitle={t("project.detail.facePickTitle", { kind: kindLabel })}
          linkedIds={linkedEntryIds}
          disabledIds={facelessIds(group, ops)}
          disabledLabel={t("project.library.noFaceImage")}
          onClose={() => setPickerOpen(false)}
          onPick={(id) => {
            // 库条目点选 = 双写（用户定案「挑一次，两处都有，不能挑完就
            // 丢」）：① 图收进该角色的形象列表（「全部」视角分组可见）；
            // ② 同步挂上本节点（「当前」视角可见）。图已在角色列表时只
            // 补挂载，不重复落库。
            if (!entity) {
              setPickerOpen(false);
              return;
            }
            const res = addPickedFace(group, entity, id, ops);
            if (res.path && nodeKey) ops.addNodeFace(nodeKey, res.path);
            setPickerOpen(false);
          }}
        />
      )}
      <DetailSection label={t("project.detail.defaultSection", { kind: kindLabel })}>
        <p className="pdetail-note">{t("project.detail.defaultHint")}</p>
        {group === "character" && (
          <div className="pdetail-f-gap">
            <VoiceRow
              voicePath={voice}
              onPick={() => {
                void (async () => {
                  try {
                    const { invoke } = await import("@tauri-apps/api/core");
                    const picked = await invoke<{ path: string }>("canvas_pick_media_file", { extensions: [...AUDIO_EXTS] });
                    ops.setVoice(entityId, picked.path);
                  } catch {
                    // 用户取消或 mock 环境无后端：静默。
                  }
                })();
              }}
              onClear={() => ops.setVoice(entityId, "")}
            />
          </div>
        )}
        <DefaultProfileFields
          key={`${group}-${entityId}`}
          initialBio={entity?.bio ?? ""}
          initialPrompt={(entity as { prompt?: string } | undefined)?.prompt ?? ""}
          bioLabel={group === "character" ? t("project.detail.bioLabel") : t("project.detail.describeLabel")}
          onCommit={(bio, prompt) => ops.saveProfile(group, entityId, bio, prompt)}
        />
      </DetailSection>
      <DetailSection label={t("project.detail.stats")}>
        <p className="pdetail-text">
          {t("project.detail.statLine", {
            episodes: (entity as ProjectCharacter | undefined)?.episode_ref_count ?? 0,
            segments: linkedSegments.length,
          })}
        </p>
      </DetailSection>
    </DetailWindow>
  );
}
// 形象卡列表工厂：当前视角与全部视角的每实体分组共用同一套 FaceCard
// 装配（卡编辑路由到所属实体，写入该实体的库数据）。fast-refresh 规则
// 不允许组件文件混出非组件函数，随唯一的其他使用方落在本文件。
/** 形象卡列表工厂：当前视角与全部视角的每实体分组共用同一套 FaceCard
 *  装配（卡编辑路由到所属实体，写入该实体的库数据）。 */
function faceCardsOf(args: {
  paths: string[];
  group: EntityPhKind;
  avatarPath: string;
  bindingsMap: Record<string, ImageBinding>;
  defProfile: { voice_path: string; bio: string; prompt: string; time_hint: string };
  entityName: string;
  refPaths: string[];
  libraryRoot: string;
  entity: ProjectCharacter | ProjectLocation | ProjectProp;
  commit(path: string, next: ImageBinding | null): void;
  pickVoice(path: string, binding: ImageBinding | null): void;
  clearVoice(path: string, binding: ImageBinding | null): void;
  remove(path: string): void;
  setAvatar(path: string): void;
  /** 节点级移出（当前视角，头像除外——头像恒兜底显示不可移出）。 */
  nodeRemove?: (path: string) => void;
  /** 兜底首卡路径（角色头像 / 场景道具旧主图）：该卡恒兜底显示，「移出
   *  本节点」禁用（实测 P3-1：场景主图卡移出可点但无效果，nodefaces 落
   *  空条目）。 */
  fallbackPath?: string;
  /** 隐藏库级「移除」（当前视角）：节点语境下放库级删图按钮极易误触，
   *  库级删除统一在「全部」视角的实体分组里做。 */
  hideRemove?: boolean;
  /** 图级标注（全部视角）：引用节点数与跨实体归属，null = 不标。 */
  faceMeta?: { owners: Map<string, string[]>; refs: Map<string, string[]> } | null;
/** 引用节点 key → 可读名（全部视角悬浮明细用）。 */
  refLabel?: (key: string) => string;
}) {
  return args.paths.map((path) => {
    const isFallback = !!args.fallbackPath && path === args.fallbackPath;
    const meta = args.faceMeta ?? null;
    const refKeys = meta?.refs.get(path) ?? [];
    const otherOwners = (meta?.owners.get(path) ?? []).slice(1);
    return (
      <FaceCard
        key={path}
        path={path}
        group={args.group}
        isAvatar={args.group === "character" && path === args.avatarPath && args.avatarPath !== ""}
        isMain={isFallback && args.group !== "character"}
        binding={args.bindingsMap[path] ?? null}
        defProfile={args.defProfile}
        entityName={args.entityName}
        removable={!args.hideRemove && args.refPaths.includes(path)}
        libraryRoot={args.libraryRoot}
        onSetAvatar={() => args.setAvatar(path)}
        onRemove={() => args.remove(path)}
        onCommit={(next) => args.commit(path, next)}
        onPickVoiceFace={() => args.pickVoice(path, args.bindingsMap[path] ?? null)}
        onClearVoiceFace={() => args.clearVoice(path, args.bindingsMap[path] ?? null)}
        nodeRemove={args.nodeRemove && !isFallback ? () => args.nodeRemove!(path) : undefined}
        refNodes={refKeys.length > 0
          ? { count: refKeys.length, list: refKeys.map((k) => (args.refLabel ? args.refLabel(k) : k)).join("、") }
          : undefined}
        alsoIn={otherOwners.length > 0 ? { names: otherOwners.join("、") } : undefined}
      />
    );
  });
}

// 引用节点可读名与每实体形象分组（自 detailFaces 随迁——唯一使用方是
// 下面的 EntityDetail；fast-refresh 规则要求组件文件只出口组件）。
/** 引用节点 key → 可读名：实体承载节点（kind:id）显示实体名，其余
 *  （eph: 占位口等）原样截短展示。悬浮明细用，仅查询不写入。 */
function nodeRefLabel(
  key: string,
  libs: { characters: ProjectCharacter[]; locations: ProjectLocation[]; props: ProjectProp[] },
): string {
  const sep = key.indexOf(":");
  if (sep > 0) {
    // 画布节点 key 的前缀是短式（char:/loc:/prop: = 实体承载节点，
    // eph: = 片段占位口），按前缀查三库解析实体名——挂载集与实体解耦，
    // 同一张图可被任何实体的节点挂载，跨实体也要能解析。
    const prefix = key.slice(0, sep);
    const id = key.slice(sep + 1);
    const name = prefix === "char"
      ? libs.characters.find((c) => c.id === id)?.name
      : prefix === "loc"
        ? libs.locations.find((l) => l.id === id)?.name
        : prefix === "prop"
          ? libs.props.find((p) => p.id === id)?.name
          : undefined;
    if (name) return name;
  }
  return key.length > 18 ? `${key.slice(0, 18)}…` : key;
}

/** 实体形象组（全部视角的每实体分块，用户定案「本集分组·可直接编辑」）：
 *  组头 = 实体名 + 张数 + 该组自己的添加形象钮；组内形象卡与单实体窗完全
 *  同构（编辑写入本组实体的库数据，跨集生效）。visiblePaths 是父级按
 *  「全窗唯一」归并后的本组陈列列表（组内重复与跨组重复均已归并），库
 *  数据仍按全量图集读写。30/批分页按组独立（防单实体巨集；key=实体 id，
 *  换实体自动重置）。 */
function EntityFaceGroup({ group, entity, visiblePaths, faceMeta, ops }: {
  group: EntityPhKind;
  entity: ProjectCharacter | ProjectLocation | ProjectProp;
  /** 父级归并后本组实际陈列的图（已去重、已扣除前面组陈列过的）。 */
  visiblePaths: string[];
  /** 图级标注（引用节点 + 跨实体归属）；null = 当前视角不传。 */
  faceMeta: { owners: Map<string, string[]>; refs: Map<string, string[]> } | null;
  ops: DetailWindowOps;
}) {
  const { t } = useTranslation();
  const refPaths = useMemo(() => entityRefPaths(group, entity), [entity, group]);
  const avatarPath = group === "character" ? ((entity as ProjectCharacter).avatar_path ?? "") : "";
  // 全量图集（绑定重建的基准，含被归并不陈列的图——归并只动展示层）。
  const gridPaths = useMemo(() => entityFacePaths(group, entity), [entity, group]);
  const bindingsMap = useMemo(() => entityBindings(entity), [entity]);
  const commitBinding = (facePath: string, next: ImageBinding | null) => {
    const list = gridPaths.flatMap((p) => {
      if (p === facePath) return next ? [next] : [];
      const b = bindingsMap[p];
      return b ? [b] : [];
    });
    ops.setImageBindings(group, entity.id, list);
  };
  const pickVoiceFor = (facePath: string, binding: ImageBinding | null) => {
    void (async () => {
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        const picked = await invoke<{ path: string }>("canvas_pick_media_file", { extensions: [...AUDIO_EXTS] });
        if (binding) commitBinding(facePath, { ...binding, voice_path: picked.path });
        else ops.setVoice(entity.id, picked.path);
      } catch {
        // 用户取消或 mock 环境无后端：静默。
      }
    })();
  };
  const clearVoiceFor = (facePath: string, binding: ImageBinding | null) => {
    if (binding) commitBinding(facePath, { ...binding, voice_path: "" });
    else ops.setVoice(entity.id, "");
  };
  const defProfile = {
    voice_path: group === "character" ? ((entity as ProjectCharacter).voice_path ?? "") : "",
    bio: entity.bio ?? "",
    prompt: (entity as { prompt?: string } | undefined)?.prompt ?? "",
    time_hint: group === "location" ? ((entity as ProjectLocation).time_hint ?? "") : "",
  };
  const [pickerOpen, setPickerOpen] = useState(false);
  // 30/批分页（每组独立；形象卡含编辑字段比纯图重，点「显示剩余」续载）。
  const [faceLimit, setFaceLimit] = useState(REF_PAGE);
  const removeRef = (refPath: string) => {
    ops.setReferences(group, entity.id, refPaths.filter((p) => p !== refPath));
  };
  return (
    <>
      <div className="pdetail-facegroup-h">
        <b className="pdetail-facegroup-name">{entity.name}</b>
        <span className="pdetail-facegroup-c">{t("project.detail.refCount", { n: visiblePaths.length })}</span>
        <button type="button" className="pdetail-ref-add" onClick={() => setPickerOpen(true)}>
          {Icons.add}{t("project.detail.refAdd")}
        </button>
      </div>
      <div className="pdetail-facelist">
        {visiblePaths.length === 0 && <div className="pdetail-empty">{t("project.detail.empty")}</div>}
        {faceCardsOf({
          paths: visiblePaths.slice(0, faceLimit), group, avatarPath, bindingsMap, defProfile,
          entityName: entity.name, refPaths, libraryRoot: ops.libraryRoot, entity,
          commit: commitBinding, pickVoice: pickVoiceFor, clearVoice: clearVoiceFor, remove: removeRef,
          setAvatar: (p) => ops.setAvatar(entity as ProjectCharacter, p),
          faceMeta,
          refLabel: (k) => nodeRefLabel(k, ops),
        })}
        {visiblePaths.length > faceLimit && (
          <button type="button" className="pdetail-more" onClick={() => setFaceLimit((n) => n + REF_PAGE)}>
            {t("project.detail.loadMore", { rest: visiblePaths.length - faceLimit })}
          </button>
        )}
      </div>
      {pickerOpen && (
        <ProjectLibraryPanel
          kind={group === "character" ? "characters" : group === "location" ? "locations" : "props"}
          mode="pick"
          pickTitle={t("project.detail.facePickTitle", { kind: t(group === "character" ? "project.canvas.typeCharacter" : group === "location" ? "project.canvas.typeLocation" : "project.canvas.typeProp") })}
          disabledIds={facelessIds(group, ops)}
          disabledLabel={t("project.library.noFaceImage")}
          onClose={() => setPickerOpen(false)}
          onPick={(id) => {
            addPickedFace(group, entity, id, ops);
            setPickerOpen(false);
          }}
        />
      )}
    </>
  );
}
