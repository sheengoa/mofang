// 标注笔画的 canvas 绘制与动作前合成（无 React 依赖）。drawStroke 一次
// 画一笔（重绘 = 清屏后逐笔调用）；compositeSelectionPng 把「帧画布 +
// 标注画布」按选区裁剪合成为 PNG dataUrl，随动作命令的 annotated 参数
// 上送后端（剥前缀解码见 Rust 侧 decode_png_frame）。合成任一环节不可
// 用（画布缺失 / toBlob 失败）返回 null，动作退化为无标注裁屏。
import type { ImageRect } from "../../domain/screenshotGeometry";
import type { Stroke } from "./markupModel";

/** 单笔画到 2D 上下文：线色/线宽取笔画自身，圆头圆角连接。 */
export function drawStroke(ctx: CanvasRenderingContext2D, stroke: Stroke): void {
  ctx.save();
  ctx.strokeStyle = stroke.color;
  ctx.fillStyle = stroke.color;
  ctx.lineWidth = stroke.width;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.beginPath();
  if (stroke.tool === "pen") {
    // 画笔：折线连接采样点（圆头连接在 4-9px 线宽下已足够平滑）。
    const [first, ...rest] = stroke.points;
    if (!first) {
      ctx.restore();
      return;
    }
    ctx.moveTo(first.x, first.y);
    for (const point of rest) ctx.lineTo(point.x, point.y);
    ctx.stroke();
    ctx.restore();
    return;
  }
  if (stroke.tool === "rect") {
    ctx.rect(stroke.x0, stroke.y0, stroke.x1 - stroke.x0, stroke.y1 - stroke.y0);
    ctx.stroke();
  } else if (stroke.tool === "ellipse") {
    const cx = (stroke.x0 + stroke.x1) / 2;
    const cy = (stroke.y0 + stroke.y1) / 2;
    ctx.ellipse(cx, cy, Math.abs(stroke.x1 - stroke.x0) / 2, Math.abs(stroke.y1 - stroke.y0) / 2, 0, 0, Math.PI * 2);
    ctx.stroke();
  } else {
    // 箭头：线身 + 实心三角头，头长随线宽缩放，方向沿起点→终点。
    ctx.moveTo(stroke.x0, stroke.y0);
    ctx.lineTo(stroke.x1, stroke.y1);
    ctx.stroke();
    const dx = stroke.x1 - stroke.x0;
    const dy = stroke.y1 - stroke.y0;
    const len = Math.hypot(dx, dy) || 1;
    const head = stroke.width * 3 + 8;
    const ux = dx / len;
    const uy = dy / len;
    const wingAngle = Math.PI / 7;
    const wing = (sign: number) => ({
      x: stroke.x1 - head * (ux * Math.cos(wingAngle) + sign * uy * Math.sin(wingAngle)),
      y: stroke.y1 - head * (uy * Math.cos(wingAngle) - sign * ux * Math.sin(wingAngle)),
    });
    const w1 = wing(1);
    const w2 = wing(-1);
    ctx.beginPath();
    ctx.moveTo(stroke.x1, stroke.y1);
    ctx.lineTo(w1.x, w1.y);
    ctx.lineTo(w2.x, w2.y);
    ctx.closePath();
    ctx.fill();
  }
  ctx.restore();
}

/** 清空并重放全部笔画（含拖拽中的预览笔）。画布尺寸先对齐帧分辨率。 */
export function redrawMarkup(
  canvas: HTMLCanvasElement,
  frameW: number,
  frameH: number,
  strokes: Stroke[],
  liveStroke: Stroke | null,
): void {
  canvas.width = frameW;
  canvas.height = frameH;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.clearRect(0, 0, frameW, frameH);
  for (const stroke of strokes) drawStroke(ctx, stroke);
  if (liveStroke) drawStroke(ctx, liveStroke);
}

/** 帧画布 + 标注画布按选区裁剪合成 PNG dataUrl；任一环节不可用返回
 *  null（调用方退化走无标注裁屏路径，行为与无标注时完全一致）。 */
export async function compositeSelectionPng(
  frame: HTMLCanvasElement | null,
  markup: HTMLCanvasElement | null,
  rect: ImageRect,
): Promise<string | null> {
  try {
    if (!frame || rect.width <= 0 || rect.height <= 0) return null;
    const out = document.createElement("canvas");
    out.width = rect.width;
    out.height = rect.height;
    const ctx = out.getContext("2d");
    if (!ctx) return null;
    ctx.drawImage(frame, rect.x, rect.y, rect.width, rect.height, 0, 0, rect.width, rect.height);
    if (markup) {
      ctx.drawImage(markup, rect.x, rect.y, rect.width, rect.height, 0, 0, rect.width, rect.height);
    }
    const blob = await new Promise<Blob | null>((resolve) => out.toBlob(resolve, "image/png"));
    if (!blob) return null;
    return await new Promise<string | null>((resolve) => {
      const reader = new FileReader();
      reader.onload = () => resolve(typeof reader.result === "string" ? reader.result : null);
      reader.onerror = () => resolve(null);
      reader.readAsDataURL(blob);
    });
  } catch {
    return null;
  }
}
