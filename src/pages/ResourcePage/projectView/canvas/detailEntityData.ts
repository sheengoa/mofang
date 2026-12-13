// 实体图集与绑定数据（自 DetailWindow.tsx 拆出）：参考图集/全量图集/
// 每图绑定/无形象条目等纯数据派生与「库条目加入形象」（fast-refresh
// 规则不允许组件文件混出非组件函数，落在本文件）——详情各分片共用；
// 派生只读不写，非法 JSON 按缺省处理。
import type { ImageBinding, ProjectCharacter, ProjectLocation, ProjectProp } from "../../../../stores/projectStore";
import type { EntityPhKind } from "./types";
import type { DetailWindowOps } from "./detailTypes";

/** 实体全量图集（与实体详情窗参考图集同语义：头像/旧主图排首位并入，
 *  已在数组中不重复入列）——片段输入卡据此一图一卡陈列（用户定案），
 *  与实体窗参考图集对称。 */
export function entityThumbPaths(kind: string, id: string, ops: DetailWindowOps): string[] {
  if (kind === "character") {
    const c = ops.characters.find((x) => x.id === id);
    if (!c) return [];
    const list = parseRefs(c.reference_paths);
    if (c.avatar_path && !list.includes(c.avatar_path)) list.unshift(c.avatar_path);
    return list;
  }
  if (kind === "location" || kind === "prop") {
    const e = kind === "location" ? ops.locations.find((x) => x.id === id) : ops.props.find((x) => x.id === id);
    if (!e) return [];
    const list = parseRefs(e.reference_paths);
    if (e.ref_path && !list.includes(e.ref_path)) list.unshift(e.ref_path);
    return list;
  }
  return [];
}

/** JSON 数组安全解析（三库 reference_paths，非法/缺省按空）。 */
export function parseRefs(raw: string | undefined): string[] {
  try {
    const list = JSON.parse(raw ?? "[]") as unknown;
    return Array.isArray(list) ? list.filter((p): p is string => typeof p === "string") : [];
  } catch {
    return [];
  }
}

/** 实体参考图集（reference_paths 为主，场景/道具旧单张 ref_path 并入；
 *  不含头像——头像不可移除）。 */
export function entityRefPaths(group: EntityPhKind, entity: ProjectCharacter | ProjectLocation | ProjectProp): string[] {
  const list = parseRefs(entity.reference_paths);
  const mainRef = group !== "character" ? ((entity as ProjectLocation | ProjectProp).ref_path ?? "") : "";
  if (mainRef && !list.includes(mainRef)) list.unshift(mainRef);
  return list;
}

/** 实体全量图集 = 参考图 + 形象头像（头像排首位，不重复入列）。 */
export function entityFacePaths(group: EntityPhKind, entity: ProjectCharacter | ProjectLocation | ProjectProp): string[] {
  const list = entityRefPaths(group, entity);
  const avatar = group === "character" ? ((entity as ProjectCharacter).avatar_path ?? "") : "";
  if (avatar && !list.includes(avatar)) list.unshift(avatar);
  return list;
}

/** 每图绑定（形象卡方案 A）：path → 独立值；未绑定 path 或字段为空 =
 *  跟随实体级默认。 */
export function entityBindings(entity: ProjectCharacter | ProjectLocation | ProjectProp): Record<string, ImageBinding> {
  const map: Record<string, ImageBinding> = {};
  try {
    const parsed = JSON.parse(entity.image_bindings ?? "[]") as unknown;
    if (Array.isArray(parsed)) {
      for (const item of parsed) {
        const p = (item as { path?: unknown } | null)?.path;
        if (item && typeof item === "object" && typeof p === "string") {
          const b = item as Partial<ImageBinding>;
          map[p] = { path: p, name: b.name ?? "", voice_path: b.voice_path ?? "", bio: b.bio ?? "", prompt: b.prompt ?? "", time_hint: b.time_hint ?? "" };
        }
      }
    }
  } catch {
    // 非法 JSON：按无绑定处理（全部跟随默认）。
  }
  return map;
}

/** 无形象图条目 id（角色无头像 / 场景道具无主图）：添加形象面板里禁点
 *  ——点了不会添加任何东西，静默无反应会被当成功能坏了。 */
export function facelessIds(group: EntityPhKind, ops: DetailWindowOps): string[] {
  const lib = group === "character" ? ops.characters : group === "location" ? ops.locations : ops.props;
  return lib
    .filter((e) => !(group === "character" ? (e as ProjectCharacter).avatar_path : (e as ProjectLocation | ProjectProp).ref_path))
    .map((e) => e.id);
}
/** 库条目加入形象（实体级）：该条目头像/主图成为新形象，名称/人设/提示
 *  词/音色（角色）自动带入为该形象的独立绑定。返回 added 时带新图路径
 *  （当前视角挂载据此同步 addNodeFace——挑一次，当前与全部两处都能看
 *  到，用户定案「不能挑完就丢」）。 */
export function addPickedFace(
  group: EntityPhKind,
  entity: ProjectCharacter | ProjectLocation | ProjectProp,
  id: string,
  ops: DetailWindowOps,
): { result: "added" | "exists" | "empty"; path?: string } {
  const lib = group === "character" ? ops.characters : group === "location" ? ops.locations : ops.props;
  const picked = lib.find((x) => x.id === id);
  if (!picked) return { result: "empty" };
  const imgPath = group === "character"
    ? (picked as ProjectCharacter).avatar_path
    : (picked as ProjectLocation | ProjectProp).ref_path;
  if (!imgPath) return { result: "empty" };
  const refPaths = entityRefPaths(group, entity);
  if (!refPaths.includes(imgPath)) {
    const gridPaths = entityFacePaths(group, entity);
    const bindingsMap = entityBindings(entity);
    ops.setReferences(group, entity.id, [...refPaths, imgPath]);
    ops.setImageBindings(group, entity.id, [
      ...gridPaths.map((p) => bindingsMap[p]).filter(Boolean),
      {
        path: imgPath,
        name: picked.name,
        voice_path: group === "character" ? ((picked as ProjectCharacter).voice_path ?? "") : "",
        bio: picked.bio,
        prompt: picked.prompt,
        time_hint: group === "location" ? ((picked as ProjectLocation).time_hint ?? "") : "",
      },
    ]);
    return { result: "added", path: imgPath };
  }
  return { result: "exists", path: imgPath };
}
