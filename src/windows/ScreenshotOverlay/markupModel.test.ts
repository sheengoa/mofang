import { describe, expect, it } from "vitest";
import {
  beginPenStroke,
  commitShapeStroke,
  extendPenStroke,
  hitStroke,
  MARKUP_COLORS,
  MARKUP_WIDTHS,
  shapeStrokeIsSubstantial,
  translateStroke,
} from "./markupModel";

describe("commitShapeStroke", () => {
  it("normalizes rect/ellipse to top-left/bottom-right regardless of drag direction", () => {
    const stroke = commitShapeStroke("rect", "#e03131", 4, 100, 200, 40, 50);
    expect(stroke).toMatchObject({ tool: "rect", x0: 40, y0: 50, x1: 100, y1: 200 });
    const ellipse = commitShapeStroke("ellipse", "#ffffff", 9, 30, 10, 20, 90);
    expect(ellipse).toMatchObject({ tool: "ellipse", x0: 20, y0: 10, x1: 30, y1: 90 });
  });

  it("keeps arrow direction from start to end", () => {
    const stroke = commitShapeStroke("arrow", "#1971c2", 4, 100, 100, 20, 30);
    expect(stroke).toMatchObject({ tool: "arrow", x0: 100, y0: 100, x1: 20, y1: 30 });
  });
});

describe("pen strokes", () => {
  it("grows by appending samples and skips coincident points", () => {
    const stroke = beginPenStroke("#f08c00", 4, 10, 10);
    extendPenStroke(stroke, 12, 14);
    extendPenStroke(stroke, 12, 14); // 完全重合不追加
    extendPenStroke(stroke, 12.4, 14.3); // 两轴差均 <1px 视为重合
    extendPenStroke(stroke, 30, 60);
    expect(stroke.points).toEqual([
      { x: 10, y: 10 },
      { x: 12, y: 14 },
      { x: 30, y: 60 },
    ]);
  });

  it("ignores extend on non-pen strokes", () => {
    const stroke = commitShapeStroke("rect", "#e03131", 4, 0, 0, 10, 10);
    extendPenStroke(stroke, 99, 99);
    expect(stroke).toMatchObject({ x0: 0, x1: 10 });
  });
});

describe("shapeStrokeIsSubstantial", () => {
  it("rejects near-zero shape drags and single-point pens", () => {
    expect(shapeStrokeIsSubstantial(commitShapeStroke("arrow", "#fff", 4, 5, 5, 6, 6))).toBe(false);
    expect(shapeStrokeIsSubstantial(commitShapeStroke("rect", "#fff", 4, 5, 5, 50, 6))).toBe(true);
    const tap = beginPenStroke("#fff", 4, 1, 1);
    expect(shapeStrokeIsSubstantial(tap)).toBe(false);
  });
});

describe("constants", () => {
  it("palette has ten unique colors, red default; widths are two tiers", () => {
    expect(MARKUP_COLORS).toHaveLength(10);
    expect(new Set(MARKUP_COLORS).size).toBe(10);
    expect(MARKUP_COLORS[0]).toBe("#e03131");
    expect(Object.keys(MARKUP_WIDTHS)).toEqual(["fine", "bold"]);
  });
});

describe("anchor consistency (预览与提交同锚同公式)", () => {
  it("rect carries the drag anchor verbatim alongside the normalized box", () => {
    // 反向拖拽：锚点在右下，展示框归一化在左上——两者并存互不覆写。
    const stroke = commitShapeStroke("rect", "#fff", 4, 100, 100, 40, 40);
    if (stroke.tool !== "rect") throw new Error("unreachable");
    expect(stroke).toMatchObject({ ax: 100, ay: 100, x0: 40, y0: 40, x1: 100, y1: 100 });
    // 以同一锚 + 新终点重算（即拖拽中的每一步）：展示框随指针变，锚不动。
    const next = commitShapeStroke(stroke.tool, stroke.color, stroke.width, stroke.ax, stroke.ay, 20, 30);
    expect(next).toMatchObject({ ax: 100, ay: 100, x0: 20, y0: 30, x1: 100, y1: 100 });
  });
});

describe("translateStroke", () => {
  it("shifts shape anchor and box, original untouched", () => {
    const stroke = commitShapeStroke("rect", "#fff", 4, 10, 20, 60, 80);
    const moved = translateStroke(stroke, -5, 7);
    expect(moved).toMatchObject({ ax: 5, ay: 27, x0: 5, y0: 27, x1: 55, y1: 87 });
    expect(stroke).toMatchObject({ ax: 10, ay: 20, x0: 10, y0: 20 });
  });

  it("shifts every pen sample", () => {
    const pen = beginPenStroke("#fff", 4, 1, 1);
    extendPenStroke(pen, 10, 5);
    const moved = translateStroke(pen, 3, -2);
    if (moved.tool !== "pen") throw new Error("unreachable");
    expect(moved.points).toEqual([
      { x: 4, y: -1 },
      { x: 13, y: 3 },
    ]);
  });

  it("keeps arrow direction semantics", () => {
    const arrow = commitShapeStroke("arrow", "#fff", 4, 50, 50, 20, 20);
    const moved = translateStroke(arrow, 10, 10);
    expect(moved).toMatchObject({ x0: 60, y0: 60, x1: 30, y1: 30 });
  });
});

describe("hitStroke", () => {
  it("hits topmost stroke and misses empty areas", () => {
    const rect = commitShapeStroke("rect", "#fff", 4, 0, 0, 100, 100);
    const ellipse = commitShapeStroke("ellipse", "#fff", 4, 200, 0, 300, 100);
    expect(hitStroke([rect, ellipse], 250, 50)).toBe(1);
    expect(hitStroke([rect, ellipse], 50, 50)).toBe(0);
    expect(hitStroke([rect, ellipse], 150, 50)).toBeNull();
    // 重叠区域取后画的一笔（自顶向下）。
    expect(hitStroke([rect, rect], 50, 50)).toBe(1);
  });

  it("hits arrow by segment distance and pen by any segment", () => {
    const arrow = commitShapeStroke("arrow", "#fff", 4, 0, 0, 100, 100);
    expect(hitStroke([arrow], 52, 48)).toBe(0);
    expect(hitStroke([arrow], 80, 20)).toBeNull();
    const pen = beginPenStroke("#fff", 4, 0, 0);
    extendPenStroke(pen, 100, 0);
    extendPenStroke(pen, 100, 100);
    expect(hitStroke([pen], 95, 5)).toBe(0);
    expect(hitStroke([pen], 50, 50)).toBeNull();
  });
});

describe("hitStroke outlineOnly（绘制工具下抓线不抓内部）", () => {
  it("rect：边线 ±pad 命中，内部与线外远处不命中；缺省模式内部仍命中", () => {
    const rect = commitShapeStroke("rect", "#fff", 4, 0, 0, 100, 100); // pad=8
    expect(hitStroke([rect], 0, 50, true)).toBe(0); // 左边线上
    expect(hitStroke([rect], 100, 100, true)).toBe(0); // 角上
    expect(hitStroke([rect], -5, 50, true)).toBe(0); // 线外侧 pad 带内
    expect(hitStroke([rect], 50, 50, true)).toBeNull(); // 内部：留给嵌套新形状
    expect(hitStroke([rect], 150, 50, true)).toBeNull(); // 线外远处
    expect(hitStroke([rect], 50, 50)).toBe(0); // 缺省（框选）实心语义
  });

  it("ellipse：轮廓环带命中、圆心不命中；缺省模式圆心命中", () => {
    const ellipse = commitShapeStroke("ellipse", "#fff", 4, 0, 0, 200, 100); // c=(100,50)
    expect(hitStroke([ellipse], 100, 0, true)).toBe(0); // 上顶点
    expect(hitStroke([ellipse], 0, 50, true)).toBe(0); // 左顶点
    expect(hitStroke([ellipse], 100, 50, true)).toBeNull(); // 圆心：嵌套地盘
    expect(hitStroke([ellipse], 100, 50)).toBe(0); // 缺省（框选）实心语义
  });

  it("arrow/pen 只有线，两种模式同判", () => {
    const arrow = commitShapeStroke("arrow", "#fff", 4, 0, 0, 100, 100);
    expect(hitStroke([arrow], 50, 50, true)).toBe(0);
    expect(hitStroke([arrow], 50, 50)).toBe(0);
  });
});
