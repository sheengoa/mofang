// 标注工具条（选区确认后随动作条出现的一段）：框选/矩形/椭圆/箭头/画笔
// 五工具 + 颜色按钮（点击弹出小色盘，见 screenshot-palette）+ 粗细两档 +
// 撤销/重做。全受控（状态在遮罩主组件），动作进行中整体禁用。样式仿动作
// 条 screenshot-bar-btn（screenshot.css）。
import { useEffect, useRef, useState, type ReactNode } from "react";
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
  paletteOpen,
  onPaletteOpenChange,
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
  /** 色盘弹层开合（状态在遮罩主组件：Esc 收盘不收场由那边裁决）。 */
  paletteOpen: boolean;
  onPaletteOpenChange: (open: boolean) => void;
  width: MarkupWidth;
  onSelectWidth: (width: MarkupWidth) => void;
  canUndo: boolean;
  canRedo: boolean;
  onUndo: () => void;
  onRedo: () => void;
  disabled: boolean;
}) {
  const { t } = useTranslation();
  const colorWrapRef = useRef<HTMLDivElement | null>(null);
  // 弹层朝向：动作条贴近屏幕顶时向下弹，否则默认向上（锚点按钮下方是
  // 选区画面，上方余量通常更大）。开合瞬间量一次即可。
  const [paletteDir, setPaletteDir] = useState<"up" | "down">("up");
  // 点击色盘外任意处收盘（含点选区/帧上——遮罩 mousedown 会先走自己的
  // 分支，这里只负责把弹层收掉）。
  useEffect(() => {
    if (!paletteOpen) return;
    const onDocMouseDown = (e: MouseEvent) => {
      if (!colorWrapRef.current?.contains(e.target as Node)) onPaletteOpenChange(false);
    };
    document.addEventListener("mousedown", onDocMouseDown, true);
    return () => document.removeEventListener("mousedown", onDocMouseDown, true);
  }, [paletteOpen, onPaletteOpenChange]);
  const togglePalette = () => {
    const rect = colorWrapRef.current?.getBoundingClientRect();
    setPaletteDir(rect && rect.top < 180 ? "down" : "up");
    onPaletteOpenChange(!paletteOpen);
  };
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
      <div className="screenshot-color-wrap" ref={colorWrapRef}>
        <button
          type="button"
          className="screenshot-bar-btn screenshot-color-btn"
          disabled={disabled}
          title={t("screenshot.markupColor")}
          aria-label={t("screenshot.markupColor")}
          aria-expanded={paletteOpen}
          aria-haspopup="true"
          onClick={togglePalette}
        >
          <span className="screenshot-color-swatch" style={{ background: color }} />
        </button>
        {paletteOpen && (
          <div
            className={`screenshot-palette${paletteDir === "down" ? " down" : ""}`}
            role="group"
            aria-label={t("screenshot.markupColor")}
          >
            {MARKUP_COLORS.map((item) => (
              <button
                key={item}
                type="button"
                className={`screenshot-color-dot${color === item ? " active" : ""}`}
                style={{ background: item }}
                disabled={disabled}
                title={`${t("screenshot.markupColor")} ${item}`}
                aria-label={`${t("screenshot.markupColor")} ${item}`}
                aria-pressed={color === item}
                onClick={() => {
                  onSelectColor(item);
                  onPaletteOpenChange(false);
                }}
              />
            ))}
          </div>
        )}
      </div>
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
