// 标注工具条（选区确认后随动作条出现的一段）：框选/矩形/椭圆/箭头/画笔
// 五工具 + 五色色板 + 粗细两档 + 撤销/重做。全受控（状态在遮罩主组件），
// 动作进行中整体禁用。样式仿动作条 screenshot-bar-btn（screenshot.css）。
import type { ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { Icons } from "../../components/Icons";
import {
  MARKUP_COLORS,
  MARKUP_WIDTHS,
  type MarkupTool,
  type MarkupWidth,
} from "./markupModel";

const TOOL_ITEMS: Array<{ key: MarkupTool; icon: ReactNode }> = [
  { key: "select", icon: Icons.crop },
  { key: "rect", icon: Icons.rectangle },
  { key: "ellipse", icon: Icons.ellipse },
  { key: "arrow", icon: Icons.arrowUpRight },
  { key: "pen", icon: Icons.edit },
];

const TOOL_LABEL_KEYS: Record<(typeof TOOL_ITEMS)[number]["key"], string> = {
  select: "markupSelect",
  rect: "markupRect",
  ellipse: "markupEllipse",
  arrow: "markupArrow",
  pen: "markupPen",
};

export function MarkupToolbar({
  activeTool,
  onSelectTool,
  color,
  onSelectColor,
  width,
  onSelectWidth,
  canUndo,
  canRedo,
  onUndo,
  onRedo,
  disabled,
}: {
  activeTool: MarkupTool;
  onSelectTool: (tool: MarkupTool) => void;
  color: string;
  onSelectColor: (color: string) => void;
  width: MarkupWidth;
  onSelectWidth: (width: MarkupWidth) => void;
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  return (
    <>
      {TOOL_ITEMS.map((item) => (
        <button
          key={item.key}
          type="button"
          className={`screenshot-bar-btn screenshot-tool-btn${activeTool === item.key ? " active" : ""}`}
          disabled={disabled}
          title={t(`screenshot.${TOOL_LABEL_KEYS[item.key]}`)}
          aria-label={t(`screenshot.${TOOL_LABEL_KEYS[item.key]}`)}
          aria-pressed={activeTool === item.key}
          onClick={() => onSelectTool(item.key)}
        >
          {item.icon}
        </button>
      ))}
      <span className="screenshot-bar-separator" />
      {MARKUP_COLORS.map((item) => (
        <button
          key={item}
          type="button"
          className={`screenshot-color-dot${color === item ? " active" : ""}`}
          style={{ background: item }}
          disabled={disabled}
          title={t("screenshot.markupColor")}
          aria-label={`${t("screenshot.markupColor")} ${item}`}
          aria-pressed={color === item}
          onClick={() => onSelectColor(item)}
        />
      ))}
      <span className="screenshot-bar-separator" />
      {(Object.keys(MARKUP_WIDTHS) as MarkupWidth[]).map((key) => (
        <button
          key={key}
          type="button"
          className={`screenshot-bar-btn screenshot-width-btn${width === key ? " active" : ""}`}
          disabled={disabled}
          title={t(`screenshot.markupWidth_${key}`)}
          aria-label={t(`screenshot.markupWidth_${key}`)}
          aria-pressed={width === key}
          onClick={() => onSelectWidth(key)}
        >
          <span className="screenshot-width-line" style={{ height: key === "fine" ? 2 : 4 }} />
        </button>
      ))}
      <span className="screenshot-bar-separator" />
      <button
        type="button"
        className="screenshot-bar-btn"
        disabled={disabled || !canUndo}
        title={t("screenshot.markupUndo")}
        aria-label={t("screenshot.markupUndo")}
        onClick={onUndo}
      >
        {Icons.undo}
      </button>
      <button
        type="button"
        className="screenshot-bar-btn"
        disabled={disabled || !canRedo}
        title={t("screenshot.markupRedo")}
        aria-label={t("screenshot.markupRedo")}
        onClick={onRedo}
      >
        {Icons.redo}
      </button>
      <span className="screenshot-bar-separator" />
    </>
  );
}
