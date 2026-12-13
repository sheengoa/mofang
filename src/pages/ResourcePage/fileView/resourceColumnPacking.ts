// 资源页分列适配层：把「高度感知最短列优先打包」接到视图模型上
// （2026-11-22 拆出——ResourcePage 顶到守卫规则 27 的 1000 行红线）。
// 比例口径与卡片渲染同源（cardGrid.resourcePreviewRatio：媒体实测命中/
// 未测 1.6 回退/非媒体固定档），高度按 320 基准列宽折算——宽度对所有列
// 相同，只影响绝对值不影响相对平衡；信息区常量让每卡按完整卡片计重。
import {
  CARD_HEIGHT_FOOTER_ESTIMATE,
  packResourceColumnsByHeight,
  resourcePreviewRatio,
} from "../../../utils/cardGrid";
import { getMediaRatio, mediaRatioKey } from "../../../domain/mediaRatios";
import type { RecordView } from "../../../domain/recordView";

/** 按估算高度把记录分进 columnCount 列（最短列优先，列内保持时间序）。 */
export function packResourceColumnsForViews<T extends { id: string }>(
  records: T[],
  columnCount: number,
  views: Map<string, RecordView>,
): T[][] {
  return packResourceColumnsByHeight(records, columnCount, (record) => {
    const view = views.get(record.id);
    if (!view) return 320 / 1.6 + CARD_HEIGHT_FOOTER_ESTIMATE;
    const measured =
      view.kind === "image" || view.kind === "video"
        ? getMediaRatio(mediaRatioKey(view.resourcePath ?? view.content, view.mediaVersion))
        : null;
    const ratio = resourcePreviewRatio(true, view.kind, measured) ?? 1.6;
    return 320 / ratio + CARD_HEIGHT_FOOTER_ESTIMATE;
  });
}
