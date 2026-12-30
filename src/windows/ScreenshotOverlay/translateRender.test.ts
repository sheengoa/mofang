// translateRender 纯函数单测：采样、排版、裁剪字节（node 环境，无 canvas）。
import { describe, expect, it } from "vitest";

import type { ImageRect } from "../../domain/screenshotGeometry";
import {
  cropFrameBytes,
  fitTranslatedText,
  sampleBlockBackground,
  type FrameBytes,
  type TranslateBlock,
} from "./translateRender";

function solidFrame(width: number, height: number, rgb: [number, number, number]): FrameBytes {
  const bytes = new Uint8ClampedArray(width * height * 4);
  for (let i = 0; i < width * height; i += 1) {
    bytes[i * 4] = rgb[0];
    bytes[i * 4 + 1] = rgb[1];
    bytes[i * 4 + 2] = rgb[2];
    bytes[i * 4 + 3] = 255;
  }
  return { bytes, width, height };
}

const CROP: ImageRect = { x: 10, y: 10, width: 200, height: 100 };

function block(x: number, y: number, width: number, height: number, translated = "你好"): TranslateBlock {
  return { x, y, width, height, source: "Hello", translated };
}

describe("sampleBlockBackground", () => {
  it("块外侧横带采样返回背景色", () => {
    const frame = solidFrame(300, 200, [240, 244, 248]);
    const bg = sampleBlockBackground(frame, CROP, block(20, 30, 100, 24));
    expect(bg).toEqual({ r: 240, g: 244, b: 248 });
  });

  it("块贴裁剪顶边时退回块内首末行采样", () => {
    const frame = solidFrame(300, 200, [20, 20, 20]);
    const bg = sampleBlockBackground(frame, CROP, block(20, 0, 100, 24));
    expect(bg).toEqual({ r: 20, g: 20, b: 20 });
  });
});

describe("fitTranslatedText", () => {
  it("短文本在大块里保持大字号单行（起试值含行距）", () => {
    const { fontSize, lines } = fitTranslatedText(block(0, 0, 200, 40), "你好");
    expect(fontSize).toBe(Math.floor(40 / 1.25));
    expect(lines).toEqual(["你好"]);
  });

  it("长文本在窄块里缩小并断成多行", () => {
    const { fontSize, lines } = fitTranslatedText(block(0, 0, 60, 30), "这是一段相当长的中文译文需要换行排版");
    expect(lines.length).toBeGreaterThan(1);
    expect(fontSize).toBeGreaterThanOrEqual(9);
    expect(fontSize).toBeLessThan(Math.floor(30 * 0.85));
    // 断行不丢字：拼回长度一致。
    expect(lines.join("").length).toBe("这是一段相当长的中文译文需要换行排版".length);
  });

  it("字号触底 9 后不再缩小（溢出交给绘制裁切）", () => {
    const { fontSize, lines } = fitTranslatedText(block(0, 0, 20, 10), "无法容 nano text");
    expect(fontSize).toBe(9);
    expect(lines.length).toBeGreaterThan(0);
  });
});

describe("cropFrameBytes", () => {
  it("从整帧抠出选区矩形且行列对齐", () => {
    // 整帧每个像素 R 通道编码为 y*1000+x，抠出后核对角点与中部像素。
    const width = 60;
    const height = 40;
    const bytes = new Uint8ClampedArray(width * height * 4);
    for (let y = 0; y < height; y += 1) {
      for (let x = 0; x < width; x += 1) {
        bytes[(y * width + x) * 4] = (y * 1000 + x) % 256;
        bytes[(y * width + x) * 4 + 3] = 255;
      }
    }
    const frame: FrameBytes = { bytes, width, height };
    const crop: ImageRect = { x: 5, y: 8, width: 12, height: 6 };
    const out = cropFrameBytes(frame, crop);
    expect(out.length).toBe(12 * 6 * 4);
    const at = (row: number, col: number) => out[(row * 12 + col) * 4];
    const encode = (y: number, x: number) => (y * 1000 + x) % 256;
    expect(at(0, 0)).toBe(encode(8, 5));
    expect(at(0, 11)).toBe(encode(8, 16));
    expect(at(5, 0)).toBe(encode(13, 5));
    expect(at(5, 11)).toBe(encode(13, 16));
  });
});
