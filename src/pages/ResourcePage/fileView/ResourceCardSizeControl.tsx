import { useTranslation } from "react-i18next";
import { RESOURCE_CARD_SIZE_MAX, RESOURCE_CARD_SIZE_MIN } from "../../../stores/settingsStore";

// 卡片大小滑杆（资源库设置面板内的一行）：展示件——即时值与防抖持久化
// 状态留在父层（拖动实时重排列表 + 网格 --card-scale 同源消费），这里只
// 画范围与读写。自 ResourcePage/index.tsx 拆出（2026-11-21：原生比例瀑布流与
// 滚动锚定两波改动叠加顶过规则 27 的 1000 行红线，此块自成一体先行外迁）。
export function ResourceCardSizeControl({
  cardSize,
  onChange,
}: {
  cardSize: number;
  onChange(size: number): void;
}) {
  const { t } = useTranslation();
  return (
    <div className="resource-card-size-section">
      <div className="resource-card-size-label">{t("resources.cardSize")}</div>
      <div className="resource-card-size-row">
        <span className="resource-card-size-end">{t("resources.cardSizeCompact")}</span>
        <input
          type="range"
          className="ui-slider resource-card-size-slider"
          min={RESOURCE_CARD_SIZE_MIN}
          max={RESOURCE_CARD_SIZE_MAX}
          step={10}
          value={cardSize}
          onChange={(event) => onChange(Number(event.target.value))}
          aria-label={t("resources.cardSize")}
        />
        <span className="resource-card-size-end">{t("resources.cardSizeSpacious")}</span>
        <span className="resource-card-size-value">{cardSize}px</span>
      </div>
      <p className="resource-card-size-hint">{t("resources.cardSizeHint")}</p>
    </div>
  );
}
