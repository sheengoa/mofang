// 截图标注的笔画模型（纯函数，无界面依赖）：工具清单、色板/粗细常量、
// 拖拽两端点 → 形状笔画、画笔笔迹的生长。坐标一律为图像像素（与帧同
// 分辨率，裁剪与合成天然精确）；CSS → 图像的落点换算走
// domain/screenshotGeometry 的 cssToImagePoint。绘制见 markupRender。

export type MarkupTool = "select" | "rect" | "ellipse" | "arrow" | "pen";

/** 色板（红 / 橙 / 黄 / 蓝 / 白）：白为深色截图上的万能色，红为默认。 */
export const MARKUP_COLORS = ["#e03131", "#f08c00", "#f5d90a", "#1971c2", "#ffffff"] as const;

/** 粗细两档（图像像素线宽）：细线适合勾重点，粗线适合大屏演示。 */
export const MARKUP_WIDTHS = { fine: 4, bold: 9 } as const;
export type MarkupWidth = keyof typeof MARKUP_WIDTHS;

interface ShapeStroke {
  tool: "rect" | "ellipse" | "arrow";
  color: string;
  width: number;
  /** 两端点（已规整为左上-右下，箭头保留起点→终点的方向语义除外）。 */
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export interface PenStroke {
  tool: "pen";
  color: string;
  width: number;
  points: Array<{ x: number; y: number }>;
}

export type Stroke = ShapeStroke | PenStroke;

/** 形状笔画：拖拽两端点 → 规整笔画。rect/ellipse 取左上-右下；arrow
 *  保留起点→终点方向（箭头头部画在终点）。 */
export function commitShapeStroke(
  tool: "rect" | "ellipse" | "arrow",
  color: string,
  width: number,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
): Stroke {
  if (tool === "arrow") {
    return { tool, color, width, x0, y0, x1, y1 };
  }
  return {
    tool,
    color,
    width,
    x0: Math.min(x0, x1),
    y0: Math.min(y0, y1),
    x1: Math.max(x0, x1),
    y1: Math.max(y0, y1),
  };
}

/** 画笔第一点。笔迹生长用 extendPenStroke（就地 push，拖拽热路径免克隆）。 */
export function beginPenStroke(color: string, width: number, x: number, y: number): PenStroke {
  return { tool: "pen", color, width, points: [{ x, y }] };
}

/** 画笔生长：就地追加采样点。调用方在 move 事件里传入最新点；去抖
 *  （与上一点重合则跳过）由这里统一管，避免零长度段堆积。 */
export function extendPenStroke(stroke: Stroke, x: number, y: number): void {
  if (stroke.tool !== "pen") return;
  const last = stroke.points[stroke.points.length - 1];
  if (last && Math.abs(last.x - x) < 1 && Math.abs(last.y - y) < 1) return;
  stroke.points.push({ x, y });
}

/** 形状拖拽是否值得提交：两端几乎重合（误触/单击）不成形，丢弃。 */
export function shapeStrokeIsSubstantial(stroke: Stroke): boolean {
  if (stroke.tool === "pen") return stroke.points.length > 1;
  return Math.abs(stroke.x1 - stroke.x0) >= 2 || Math.abs(stroke.y1 - stroke.y0) >= 2;
}
