// 截图遮罩的选区几何（纯函数）：拖拽矩形规整、视口钳制、CSS→图像像素
// 换算、动作条定位与贴图窗缩放尺寸。遮罩窗窗口尺寸 = 帧文件物理像素
// 铺满屏幕，因此 1 图像 px = (帧宽 / 视口 CSS 宽) CSS px——换算系数按
// 帧宽与视口宽的比值实时计算，不直接信任 devicePixelRatio（窗口被
// WM 微调或缩放系数切换时依然正确）。

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface ImageRect {
  x: number;
  y: number;
  width: number;
  height: number;
}

/** 拖拽两端点 → 正矩形（负方向拖拽也成立）。 */
export function normalizeRect(x1: number, y1: number, x2: number, y2: number): Rect {
  return {
    x: Math.min(x1, x2),
    y: Math.min(y1, y2),
    width: Math.abs(x2 - x1),
    height: Math.abs(y2 - y1),
  };
}

/** 点是否落在矩形内（含边缘）：双击命中判定等鼠标交互共用。 */
export function rectContainsPoint(rect: Rect, x: number, y: number): boolean {
  return (
    x >= rect.x && x <= rect.x + rect.width && y >= rect.y && y <= rect.y + rect.height
  );
}

/** 矩形钳回视口（拖出屏幕边缘的部分裁掉）。 */
export function clampRect(rect: Rect, viewportW: number, viewportH: number): Rect {
  const x = Math.max(0, Math.min(rect.x, viewportW));
  const y = Math.max(0, Math.min(rect.y, viewportH));
  return {
    x,
    y,
    width: Math.max(0, Math.min(rect.width, viewportW - x)),
    height: Math.max(0, Math.min(rect.height, viewportH - y)),
  };
}

/** CSS 点 → 图像像素点（取整）。换算系数口径与 cssToImageRect 一致
 *  （帧尺寸/视口尺寸），标注笔画的落点换算共用；视口退化时返回 null。 */
export function cssToImagePoint(
  x: number,
  y: number,
  frameW: number,
  frameH: number,
  viewportW: number,
  viewportH: number,
): { x: number; y: number } | null {
  if (frameW <= 0 || frameH <= 0 || viewportW <= 0 || viewportH <= 0) return null;
  return {
    x: Math.max(0, Math.min(frameW - 1, Math.round((x * frameW) / viewportW))),
    y: Math.max(0, Math.min(frameH - 1, Math.round((y * frameH) / viewportH))),
  };
}

/** CSS 选区 → 图像像素选区（取整，至少 1px）。帧与视口的换算系数由
 *  帧尺寸/视口尺寸给出，选区先按系数缩放再钳回帧内。 */
export function cssToImageRect(
  rect: Rect,
  frameW: number,
  frameH: number,
  viewportW: number,
  viewportH: number,
): ImageRect | null {
  if (frameW <= 0 || frameH <= 0 || viewportW <= 0 || viewportH <= 0) return null;
  if (rect.width <= 0 || rect.height <= 0) return null;
  const scaleX = frameW / viewportW;
  const scaleY = frameH / viewportH;
  const x = Math.max(0, Math.round(rect.x * scaleX));
  const y = Math.max(0, Math.round(rect.y * scaleY));
  const width = Math.min(frameW - x, Math.max(1, Math.round(rect.width * scaleX)));
  const height = Math.min(frameH - y, Math.max(1, Math.round(rect.height * scaleY)));
  if (width <= 0 || height <= 0) return null;
  return { x, y, width, height };
}

/** 动作条落位：优先贴选区下缘左对齐，放不下（贴边溢出）则翻到选区上缘，
 *  水平方向钳回视口内留 8px 边距。 */
export function placeActionBar(
  rect: Rect,
  barW: number,
  barH: number,
  viewportW: number,
  viewportH: number,
): { x: number; y: number } {
  const margin = 8;
  let x = rect.x;
  let y = rect.y + rect.height + 12;
  if (y + barH > viewportH - margin) {
    y = rect.y - barH - 12;
  }
  if (y < margin) y = margin;
  if (x + barW > viewportW - margin) {
    x = viewportW - barW - margin;
  }
  if (x < margin) x = margin;
  return { x: Math.round(x), y: Math.round(y) };
}

/** 贴图窗显示尺寸：自然像素 × 缩放系数（逻辑 px），钳进 maxW/maxH 时
 *  保持宽高比；绝对下限 40、上限 16000。首帧适配与滚轮缩放共用。 */
export function pinDisplaySize(
  frameW: number,
  frameH: number,
  zoom: number,
  maxW: number,
  maxH: number,
): { width: number; height: number } {
  if (frameW <= 0 || frameH <= 0) return { width: 120, height: 90 };
  const z = Math.max(0.02, Math.min(8, zoom));
  let width = frameW * z;
  let height = frameH * z;
  const scale = Math.min(1, maxW / width, maxH / height);
  width = Math.max(40, Math.min(width * scale, 16000));
  height = Math.max(40, Math.min(height * scale, 16000));
  return { width: Math.round(width), height: Math.round(height) };
}
