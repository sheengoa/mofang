// 截图标注的笔画模型（纯函数，无界面依赖）：工具清单、色板/粗细常量、
// 拖拽两端点 → 形状笔画、画笔笔迹的生长、笔画平移与命中判定（选中工具
// 下拖动已画形状改位置）。坐标一律为图像像素（与帧同分辨率，裁剪与合成
// 天然精确）；CSS → 图像的落点换算走 domain/screenshotGeometry 的
// cssToImagePoint。绘制见 markupRender。

export type MarkupTool = "select" | "rect" | "ellipse" | "arrow" | "pen";

/** 色板（红 / 橙 / 黄 / 绿 / 青 / 蓝 / 紫 / 粉 / 白 / 黑）：弹层色盘按
 *  5×2 排布；白为深色截图上的万能色，黑配浅色截图，红为默认。 */
export const MARKUP_COLORS = [
  "#e03131",
  "#f08c00",
  "#f5d90a",
  "#2f9e44",
  "#15aabf",
  "#1971c2",
  "#7048e8",
  "#f783ac",
  "#ffffff",
  "#1d1d1f",
] as const;

/** 粗细两档（图像像素线宽）：细线适合勾重点，粗线适合大屏演示。 */
export const MARKUP_WIDTHS = { fine: 4, bold: 9 } as const;
export type MarkupWidth = keyof typeof MARKUP_WIDTHS;

interface ShapeStroke {
  tool: "rect" | "ellipse" | "arrow";
  color: string;
  width: number;
  /** 拖拽锚点（按下位置）：预览与提交共用同一锚——迭代归一化会让 x0/y0
   *  随指针漂移（反向拖拽时漂到对角），预览与提交一旦不同源就会出现
   *  「拖拽中一态、松手另一态」。 */
  ax: number;
  ay: number;
  /** 归一化展示框（左上-右下）；箭头的 x0/y0 = 锚点（起点方向语义）。 */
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

/** 形状笔画：锚点 + 当前指针位置 → 笔画。rect/ellipse 归一化出展示框；
 *  arrow 保留锚点→指针的方向（箭头头部画在指针侧）。 */
export function commitShapeStroke(
  tool: "rect" | "ellipse" | "arrow",
  color: string,
  width: number,
  ax: number,
  ay: number,
  px: number,
  py: number,
): Stroke {
  if (tool === "arrow") {
    return { tool, color, width, ax, ay, x0: ax, y0: ay, x1: px, y1: py };
  }
  return {
    tool,
    color,
    width,
    ax,
    ay,
    x0: Math.min(ax, px),
    y0: Math.min(ay, py),
    x1: Math.max(ax, px),
    y1: Math.max(ay, py),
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

/** 整笔平移（克隆返回，原笔画不动）：选中工具下拖动已画形状改位置。 */
export function translateStroke(stroke: Stroke, dx: number, dy: number): Stroke {
  if (stroke.tool === "pen") {
    return {
      ...stroke,
      points: stroke.points.map((point) => ({ x: point.x + dx, y: point.y + dy })),
    };
  }
  return {
    ...stroke,
    ax: stroke.ax + dx,
    ay: stroke.ay + dy,
    x0: stroke.x0 + dx,
    y0: stroke.y0 + dy,
    x1: stroke.x1 + dx,
    y1: stroke.y1 + dy,
  };
}

/** 点到线段的最短距离（箭头/画笔命中判定用）。 */
function segmentDistance(
  px: number,
  py: number,
  x0: number,
  y0: number,
  x1: number,
  y1: number,
): number {
  const dx = x1 - x0;
  const dy = y1 - y0;
  const lengthSq = dx * dx + dy * dy;
  if (lengthSq === 0) return Math.hypot(px - x0, py - y0);
  const t = Math.max(0, Math.min(1, ((px - x0) * dx + (py - y0) * dy) / lengthSq));
  return Math.hypot(px - (x0 + t * dx), py - (y0 + t * dy));
}

/** 命中判定：指针是否点在某笔上（自顶向下 = 数组尾部优先）。命中容差
 *  pad 取线宽的一半加 6px，细线也好抓。缺省（框选工具）rect/ellipse 按
 *  实心区域——按住框内任何位置都能把整笔拖走；outlineOnly = true（绘制
 *  工具下抓已有形状）只认可见线条：rect 按边框环带、ellipse 按轮廓环带，
 *  按内部空白不命中——那里仍是画嵌套新形状的地盘；arrow/pen 本就只有
 *  线，两种模式同判（线段距离）。 */
export function hitStroke(strokes: Stroke[], px: number, py: number, outlineOnly = false): number | null {
  for (let i = strokes.length - 1; i >= 0; i--) {
    const stroke = strokes[i];
    const pad = stroke.width / 2 + 6;
    if (stroke.tool === "pen") {
      for (let j = 0; j < stroke.points.length - 1; j++) {
        const a = stroke.points[j];
        const b = stroke.points[j + 1];
        if (segmentDistance(px, py, a.x, a.y, b.x, b.y) <= pad) return i;
      }
      continue;
    }
    if (stroke.tool === "rect") {
      const inBand =
        px >= stroke.x0 - pad &&
        px <= stroke.x1 + pad &&
        py >= stroke.y0 - pad &&
        py <= stroke.y1 + pad;
      if (outlineOnly) {
        // 边框环带：外扩 pad 矩形以内，且贴着任一边（含角）。
        if (inBand && (px <= stroke.x0 + pad || px >= stroke.x1 - pad || py <= stroke.y0 + pad || py >= stroke.y1 - pad)) {
          return i;
        }
      } else if (inBand) {
        return i;
      }
    } else if (stroke.tool === "ellipse") {
      const cx = (stroke.x0 + stroke.x1) / 2;
      const cy = (stroke.y0 + stroke.y1) / 2;
      const rx = Math.max((stroke.x1 - stroke.x0) / 2, 1);
      const ry = Math.max((stroke.y1 - stroke.y0) / 2, 1);
      const outerX = (px - cx) / (rx + pad);
      const outerY = (py - cy) / (ry + pad);
      if (outlineOnly) {
        // 轮廓环带：外扩 pad 椭圆以内、内缩 pad 椭圆以外（极扁椭圆内缩
        // 后趋近 1px，整幅都在 pad 带内——与「处处贴线」的直觉一致）。
        const innerX = (px - cx) / Math.max(rx - pad, 1);
        const innerY = (py - cy) / Math.max(ry - pad, 1);
        if (outerX * outerX + outerY * outerY <= 1 && innerX * innerX + innerY * innerY >= 1) {
          return i;
        }
      } else if (outerX * outerX + outerY * outerY <= 1) {
        return i;
      }
    } else {
      if (segmentDistance(px, py, stroke.x0, stroke.y0, stroke.x1, stroke.y1) <= pad) return i;
    }
  }
  return null;
}
