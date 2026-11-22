// 卡片网格几何：资源库 / 剪切板 / 快捷输入三页共用的多列卡片布局纯函数。
// 列数是 JS 计算（非 CSS auto-fit）：最少两列、随容器宽度增长、上限钳制，
// 搭配 hooks/useCardColumns 的 ResizeObserver 实时跟随。
// 分列策略两口径：剪切板/快捷输入用等数量交错（splitResourceColumns，配
// dnd 还原 restoreInterleavedOrder）；资源页原生比例用高度感知最短列优先
// （packResourceColumnsByHeight，竖版视频 vs 横图列高差异大，轮流分配会让
// 矮列提前收尾、列表尾部出现大段空腔——2026-11-22 用户实测截图定案）。
// 命名沿用历史 Resource 前缀（同 quick_input / phrases 惯例）。

import { clampPreviewRatio } from "../domain/mediaRatios";

// 「标准」档位的最小列宽，卡片大小滑块的缩放基准值——320（2026-11-21
// 用户定案，原 460 历史默认观感偏大）。默认档 = resourceCardScale 1.0，
// 与 settingsStore 的 RESOURCE_CARD_SIZE_DEFAULT 必须同值同步改：
// 基准若仍挂在旧值上，默认档会撞 0.8 缩放下限，标题只剩 9.6px。
export const RESOURCE_COLUMN_MIN_WIDTH = 320;

// 主窗口紧凑档（剪切板/快捷输入卡片）：内容相对不多，默认档比资源库
// 小一档，1440px 主窗口排 3-4 列。
export const COMPACT_CARD_MIN_WIDTH = 300;
const RESOURCE_COLUMN_GAP = 10;
// 列数上限（历史口径，剪切板/快捷输入沿用）：防止超宽窗口出现过窄卡片。
const RESOURCE_COLUMN_MAX = 5;
/** 资源页专用更高列数上限：卡片大小滑块 360px 以下需要列宽真的跟随变小
 *  （此前 5 列触顶、列宽冻结，200~360 成无效区；原生比例排布无留白浪费，
 *  小卡可用），文字可读性仍由 resourceCardScale 的 0.8 缩放地板兜底。
 *  仅资源页经 useCardColumns 第三参启用，剪切板/快捷输入维持 5 列不变。 */
export const RESOURCE_COLUMN_MAX_EXPANDED = 8;

// 卡片内部尺寸的缩放系数钳制：上限 1.35 让大档内容随之放大；下限 1.0
// （2026-11-21 用户定案「无论怎么调整都可以」）——拖小只收窄卡片、增加
// 列数，文字永不低于基准（320 档 = 1.0 = 标题 12px）。旧下限 0.8 会让
// 200–255 段标题跌回 9.6px，与「320 标题太小」同病换位。
const CARD_SCALE_MIN = 1;
const CARD_SCALE_MAX = 1.35;

// 原生比例排布下非媒体卡的预览框档位（宽/高比，资源页专用）：媒体卡
// 比例由素材实测（domain/mediaRatios），这三类没有素材比例可言，按
// 内容价值定档——文本卡最高（盒子越高可见正文越多）、音频方档、
// 文件卡最矮（仅图标与元信息）。
export const NON_MEDIA_PREVIEW_RATIOS: Record<"text" | "audio" | "file", number> = {
  text: 0.8,
  audio: 1,
  file: 1.3,
};

/** 卡片内部尺寸（字号/内边距等）相对基准的等比缩放系数。 */
export function resourceCardScale(cardSize: number): number {
  if (!Number.isFinite(cardSize) || cardSize <= 0) return 1;
  return Math.min(CARD_SCALE_MAX, Math.max(CARD_SCALE_MIN, cardSize / RESOURCE_COLUMN_MIN_WIDTH));
}

/** 原生比例排布的媒体卡「未测量」回退比例（宽/高）：与卡片 CSS 基础回退
 *  16:10 同值——列表打包估算与卡片首帧渲染一致，测量命中后原地贴合。 */
export const PREVIEW_RATIO_UNMEASURED = 1.6;

/** 预览框比例决策（ResourceCard 渲染与列表打包共用一份口径）：
 *  非原生比例排布返回 null（调用方走各自 CSS 统一 16:10）；媒体卡实测
 *  命中按实测钳制（超高/超宽两端钳制在 domain/mediaRatios），未测到回退
 *  1.6；文本/音频/文件按内容价值定档（NON_MEDIA_PREVIEW_RATIOS）。 */
export function resourcePreviewRatio(
  nativeRatio: boolean,
  kind: string,
  measuredRatio: number | null,
): number | null {
  if (!nativeRatio) return null;
  if (kind === "image" || kind === "video") {
    return measuredRatio !== null ? clampPreviewRatio(measuredRatio) : PREVIEW_RATIO_UNMEASURED;
  }
  if (kind === "text" || kind === "audio" || kind === "file") {
    return NON_MEDIA_PREVIEW_RATIOS[kind];
  }
  return null;
}

/** 高度估算的信息区常量（标题两行 + 元信息行）：打包只关心列间相对平衡，
 *  常量项每卡相同不改变平衡结果，但让「预览占比高的卡」和「矮卡」在
 *  高度账上都按完整卡片计重，避免把整列压成纯预览的错觉。 */
export const CARD_HEIGHT_FOOTER_ESTIMATE = 72;

/** 高度感知分列（资源页原生比例专属）：逐卡放入当前估算最矮的列，矮列
 *  先喂高卡、高列先喂矮卡，各列收尾高度接近——列表尾部不再出现「矮列
 *  已排完、长列孤零零在左」的大段空腔。列内保持时间序；估算高度相同的
 *  均匀卡片序列行为与等数量交错一致（每步并列取最左列）。资源页拖拽
 *  排序已移除，无 dnd 槽位映射依赖；剪切板/快捷输入继续用交错分配。 */
export function packResourceColumnsByHeight<T>(
  items: T[],
  columnCount: number,
  estimateHeight: (item: T) => number,
): T[][] {
  const count = Math.max(1, Math.floor(columnCount));
  const columns = Array.from({ length: count }, () => [] as T[]);
  const heights = new Array<number>(count).fill(0);
  items.forEach((item) => {
    const raw = estimateHeight(item);
    const height = Number.isFinite(raw) && raw > 0 ? raw : 300;
    let target = 0;
    for (let i = 1; i < count; i++) {
      if (heights[i] < heights[target]) target = i;
    }
    columns[target].push(item);
    heights[target] += height;
  });
  return columns;
}

export function computeResourceColumnCount(
  width: number,
  minColumnWidth: number = RESOURCE_COLUMN_MIN_WIDTH,
  maxColumns: number = RESOURCE_COLUMN_MAX,
): number {
  if (!Number.isFinite(width) || width <= 0) return 2;
  const usable = width + RESOURCE_COLUMN_GAP;
  const columnSlot = minColumnWidth + RESOURCE_COLUMN_GAP;
  const count = Math.floor(usable / columnSlot);
  // 下限 1 列：主窗口 minWidth 480 下内容区 ~390px 排两列只有 ~190px/列，
  // 卡片文字换行破碎——窄窗宁团单列（与 <560px 单列的响应式意图一致）。
  // 宽度非法/未量得时仍回退 2（初始渲染的安全默认）。
  return Math.min(maxColumns, Math.max(1, count));
}

// 交错分配保证双列布局按行阅读时与时间顺序一致。
export function splitResourceColumns<T>(items: T[], columnCount: number): T[][] {
  const count = Math.max(1, Math.floor(columnCount));
  const columns = Array.from({ length: count }, () => [] as T[]);
  items.forEach((item, index) => {
    columns[index % count].push(item);
  });
  return columns;
}

/** 交错分配的逆变换：把分列瀑布流的 DOM 序（列主序）数组还原为逻辑序。
 *  dnd-kit 的 items/DOM 顺序必须与渲染序一致（分列后是列主序），拖拽
 *  提交 reorder 时需要还原回列表的逻辑序。 */
export function restoreInterleavedOrder(
  logicalBefore: string[],
  domAfter: string[],
  columnCount: number,
): string[] {
  const domBefore = splitResourceColumns(logicalBefore, columnCount).flat();
  const pos = new Map(domBefore.map((id, index) => [id, index]));
  return logicalBefore.map((id) => {
    const p = pos.get(id);
    return p !== undefined && p < domAfter.length ? domAfter[p] : id;
  });
}
