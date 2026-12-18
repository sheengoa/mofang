import { describe, expect, it } from "vitest";
import {
  beginPenStroke,
  commitShapeStroke,
  extendPenStroke,
  MARKUP_COLORS,
  MARKUP_WIDTHS,
  shapeStrokeIsSubstantial,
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
  it("palette has five unique colors, red default; widths are two tiers", () => {
    expect(MARKUP_COLORS).toHaveLength(5);
    expect(new Set(MARKUP_COLORS).size).toBe(5);
    expect(Object.keys(MARKUP_WIDTHS)).toEqual(["fine", "bold"]);
  });
});
