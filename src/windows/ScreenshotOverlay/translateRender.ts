// 翻译盖图渲染（2026-12-30）：把后端返回的块级译文画回选区，微信式
// 「原文抹掉、译文盖回」。坐标系：payload 块坐标是选区裁剪图的图像像素
// （与 frameData 同尺度），层 canvas 的 backing store 直接用选区像素
// 尺寸、CSS 拉伸到选区显示矩形（与主帧 canvas 同一映射），块坐标在层
// 内 1:1 无需换算。
// 采样与排版是纯函数（frameData 字节 + 几何），jsdom 可测；绘制对 ctx
// 缺失静默跳过（jsdom 无光栅化，守卫见 index.test.tsx 的同一约定）。

import type { ImageRect } from "../../domain/screenshotGeometry";

export interface FrameBytes {
  bytes: Uint8ClampedArray;
  width: number;
  height: number;
}

export interface TranslateBlock {
  x: number;
  y: number;
  width: number;
  height: number;
  source: string;
  translated: string;
}

export interface TranslatePayload {
  width: number;
  height: number;
  lang: string;
  sameLang: boolean;
  blocks: TranslateBlock[];
}

export interface Rgb {
  r: number;
  g: number;
  b: number;
}

/** 译文最小字号（图像像素）：再小可读性崩坏，宁可溢出裁切。 */
const MIN_FONT_SIZE = 9;
const LINE_HEIGHT_RATIO = 1.25;

/** frameData 里取裁剪区内 (cx, cy) 一个像素（crop 相对坐标），出界返回 null。 */
function pixelAt(frame: FrameBytes, crop: ImageRect, cx: number, cy: number): Rgb | null {
  const fx = crop.x + cx;
  const fy = crop.y + cy;
  if (fx < 0 || fy < 0 || fx >= frame.width || fy >= frame.height) return null;
  const offset = (fy * frame.width + fx) * 4;
  return { r: frame.bytes[offset], g: frame.bytes[offset + 1], b: frame.bytes[offset + 2] };
}

/** 块背景取色：优先采块外侧 2px 的上下两条横带（那里必然没有文字），
 * 贴边时退回块内首末行。横向按块宽 16 步长采样取均值。 */
export function sampleBlockBackground(frame: FrameBytes, crop: ImageRect, block: TranslateBlock): Rgb {
  const step = Math.max(1, Math.floor(block.width / 16));
  const rows: number[] = [];
  if (block.y - 2 >= 0) rows.push(block.y - 2);
  if (block.y + block.height + 1 < crop.height) rows.push(block.y + block.height + 1);
  if (rows.length === 0) rows.push(block.y, block.y + block.height - 1);
  let r = 0;
  let g = 0;
  let b = 0;
  let count = 0;
  for (const row of rows) {
    for (let cx = block.x; cx <= block.x + block.width - 1; cx += step) {
      const pixel = pixelAt(frame, crop, cx, row);
      if (!pixel) continue;
      r += pixel.r;
      g += pixel.g;
      b += pixel.b;
      count += 1;
    }
  }
  if (count === 0) return { r: 255, g: 255, b: 255 };
  return { r: Math.round(r / count), g: Math.round(g / count), b: Math.round(b / count) };
}

function isCjkChar(ch: string): boolean {
  const code = ch.codePointAt(0) ?? 0;
  return (
    (code >= 0x4e00 && code <= 0x9fff) ||
    (code >= 0x3400 && code <= 0x4dbf) ||
    (code >= 0x3000 && code <= 0x303f) ||
    (code >= 0xff00 && code <= 0xffef) ||
    (code >= 0x3040 && code <= 0x30ff)
  );
}

/** 近似字宽：CJK 全宽、西文 0.55 倍（无逐字符度量，排版只需数量级正确）。 */
function charWidth(ch: string, fontSize: number): number {
  return isCjkChar(ch) ? fontSize : fontSize * 0.55;
}

/** 按宽度断行：CJK 逐字，西文在空格处回退断词。 */
function wrapText(text: string, maxWidth: number, fontSize: number): string[] {
  const lines: string[] = [];
  let current = "";
  let currentWidth = 0;
  let lastSpace = -1;
  for (const ch of text) {
    const width = charWidth(ch, fontSize);
    if (currentWidth + width > maxWidth && current.length > 0) {
      if (lastSpace >= 0 && lastSpace < current.length - 1) {
        lines.push(current.slice(0, lastSpace));
        current = current.slice(lastSpace + 1) + ch;
        currentWidth = [...current].reduce((sum, c) => sum + charWidth(c, fontSize), 0);
      } else {
        lines.push(current);
        current = ch;
        currentWidth = width;
      }
      lastSpace = -1;
      continue;
    }
    currentWidth += width;
    if (ch === " ") lastSpace = current.length;
    current += ch;
  }
  if (current.length > 0) lines.push(current);
  return lines;
}

/** 译文排版：字号起试值 = min(块高 85%, 块高 ÷ 行距)（单行也含行距放得
 * 下），放不下逐步缩小到下限；返回实际字号与断行结果（溢出由绘制端
 * 裁切兜底）。 */
export function fitTranslatedText(
  block: TranslateBlock,
  text: string,
): { fontSize: number; lines: string[] } {
  const initial = Math.min(
    Math.floor(block.height * 0.85),
    Math.floor(block.height / LINE_HEIGHT_RATIO),
  );
  let fontSize = Math.max(MIN_FONT_SIZE, initial);
  let lines = wrapText(text, Math.max(8, block.width - 4), fontSize);
  const fits = (size: number, wrapped: string[]) =>
    wrapped.length * size * LINE_HEIGHT_RATIO <= block.height;
  while (!fits(fontSize, lines) && fontSize > MIN_FONT_SIZE) {
    fontSize -= 1;
    lines = wrapText(text, Math.max(8, block.width - 4), fontSize);
  }
  return { fontSize, lines };
}

/** 相对亮度的粗判：>150 视为浅背景配深字，否则深背景配浅字。 */
function textColorFor(bg: Rgb): string {
  const luma = 0.299 * bg.r + 0.587 * bg.g + 0.114 * bg.b;
  return luma > 150 ? "#1a1a1a" : "#fafafa";
}

/** 选区裁剪字节：从整帧 RGBA 里抠出 crop 矩形（层 canvas 的 putImageData 输入）。 */
export function cropFrameBytes(frame: FrameBytes, crop: ImageRect): Uint8ClampedArray<ArrayBuffer> {
  const out = new Uint8ClampedArray(crop.width * crop.height * 4);
  for (let row = 0; row < crop.height; row += 1) {
    const sourceY = crop.y + row;
    if (sourceY < 0 || sourceY >= frame.height) continue;
    for (let col = 0; col < crop.width; col += 1) {
      const sourceX = crop.x + col;
      if (sourceX < 0 || sourceX >= frame.width) continue;
      const sourceOffset = (sourceY * frame.width + sourceX) * 4;
      const targetOffset = (row * crop.width + col) * 4;
      out[targetOffset] = frame.bytes[sourceOffset];
      out[targetOffset + 1] = frame.bytes[sourceOffset + 1];
      out[targetOffset + 2] = frame.bytes[sourceOffset + 2];
      out[targetOffset + 3] = frame.bytes[sourceOffset + 3];
    }
  }
  return out;
}

/** 把翻译结果画上层 canvas：底图 = 选区原图，逐块填背景色后排版绘制
 * 译文。ctx 缺失（jsdom）静默跳过——像素级验证走 e2e。 */
export function drawTranslateResult(
  canvas: HTMLCanvasElement,
  frame: FrameBytes,
  crop: ImageRect,
  blocks: TranslateBlock[],
): void {
  canvas.width = crop.width;
  canvas.height = crop.height;
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.putImageData(new ImageData(cropFrameBytes(frame, crop), crop.width, crop.height), 0, 0);
  for (const block of blocks) {
    const text = block.translated.trim() || block.source;
    const bg = sampleBlockBackground(frame, crop, block);
    ctx.fillStyle = `rgb(${bg.r},${bg.g},${bg.b})`;
    ctx.fillRect(block.x, block.y, block.width, block.height);
    const { fontSize, lines } = fitTranslatedText(block, text);
    const lineHeight = fontSize * LINE_HEIGHT_RATIO;
    const startY =
      block.y + (block.height - lines.length * lineHeight) / 2 + lineHeight / 2;
    ctx.fillStyle = textColorFor(bg);
    ctx.font = `${fontSize}px system-ui, sans-serif`;
    ctx.textBaseline = "middle";
    lines.forEach((line, index) => {
      ctx.fillText(line, block.x + 2, startY + index * lineHeight);
    });
  }
}

/** 合成盖图结果为 PNG data URL（复制用）；canvas 不可用时返回 null。 */
export async function compositeTranslatedPng(canvas: HTMLCanvasElement | null): Promise<string | null> {
  if (!canvas || canvas.width === 0 || canvas.height === 0) return null;
  try {
    return canvas.toDataURL("image/png");
  } catch {
    return null;
  }
}
