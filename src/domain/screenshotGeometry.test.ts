import { describe, expect, it } from "vitest";
import {
  clampRect,
  cssToImagePoint,
  cssToImageRect,
  handleCursor,
  handlePoint,
  hitResizeHandle,
  moveRectClamped,
  normalizeRect,
  placeActionBar,
  pinDisplaySize,
  rectContainsPoint,
  resizeRectByHandle,
} from "./screenshotGeometry";

describe("selection adjust geometry", () => {
  const rect = { x: 100, y: 100, width: 60, height: 40 };

  it("handlePoint lands on corners and edge midpoints", () => {
    expect(handlePoint(rect, "nw")).toEqual({ x: 100, y: 100 });
    expect(handlePoint(rect, "se")).toEqual({ x: 160, y: 140 });
    expect(handlePoint(rect, "n")).toEqual({ x: 130, y: 100 });
    expect(handlePoint(rect, "w")).toEqual({ x: 100, y: 120 });
  });

  it("hitResizeHandle matches near handles only", () => {
    expect(hitResizeHandle(rect, 104, 102, 10)).toBe("nw");
    expect(hitResizeHandle(rect, 130, 100, 10)).toBe("n");
    expect(hitResizeHandle(rect, 130, 120, 10)).toBeNull(); // 框中心不命中
    expect(hitResizeHandle(rect, 130, 105, 4)).toBeNull(); // 半径不够不命中
  });

  it("handleCursor pairs diagonal and axis cursors", () => {
    expect(handleCursor("nw")).toBe("nwse-resize");
    expect(handleCursor("se")).toBe("nwse-resize");
    expect(handleCursor("ne")).toBe("nesw-resize");
    expect(handleCursor("e")).toBe("ew-resize");
    expect(handleCursor("s")).toBe("ns-resize");
  });

  it("resizeRectByHandle drags the moving edge and clamps to min and viewport", () => {
    // se 往右下拖：左上锚边不动。
    expect(resizeRectByHandle(rect, "se", 200, 180, 800, 600, 6)).toEqual({
      x: 100, y: 100, width: 100, height: 80,
    });
    // nw 往右下拖过头：被拖边贴死 min。
    expect(resizeRectByHandle(rect, "nw", 160, 160, 800, 600, 6)).toEqual({
      x: 154, y: 134, width: 6, height: 6,
    });
    // 指针出视口：钳回视口内（se 只动右下边，锚边 y0 不动）。
    expect(resizeRectByHandle(rect, "se", 2000, -50, 800, 600, 6)).toEqual({
      x: 100, y: 100, width: 700, height: 6,
    });
    // e 单边：另一条轴不动。
    expect(resizeRectByHandle(rect, "e", 200, 120, 800, 600, 6)).toEqual({
      x: 100, y: 100, width: 100, height: 40,
    });
  });

  it("moveRectClamped translates and keeps the rect inside the viewport", () => {
    expect(moveRectClamped(rect, 30, 20, 800, 600)).toEqual({ x: 130, y: 120, width: 60, height: 40 });
    // 拖出右缘/上缘：钳回。
    expect(moveRectClamped(rect, 2000, -500, 800, 600)).toEqual({ x: 740, y: 0, width: 60, height: 40 });
  });
});

describe("cssToImagePoint", () => {
  it("scales by the same frame/viewport ratio as cssToImageRect", () => {
    // 1920 帧铺 1536 视口（1.25 dpr）：与 cssToImageRect 同一系数口径。
    expect(cssToImagePoint(8, 8, 1920, 1080, 1536, 864)).toEqual({ x: 10, y: 10 });
    // 钳回帧内：视口外点取帧边缘。
    expect(cssToImagePoint(2000, -5, 1920, 1080, 1536, 864)).toEqual({ x: 1919, y: 0 });
  });

  it("rejects degenerate viewports", () => {
    expect(cssToImagePoint(1, 1, 100, 100, 0, 100)).toBeNull();
    expect(cssToImagePoint(1, 1, 0, 100, 100, 100)).toBeNull();
  });
});

describe("rectContainsPoint", () => {
  it("accepts points inside and on the edges", () => {
    const rect = { x: 100, y: 100, width: 60, height: 40 };
    expect(rectContainsPoint(rect, 130, 120)).toBe(true);
    expect(rectContainsPoint(rect, 100, 100)).toBe(true); // 左上角
    expect(rectContainsPoint(rect, 160, 140)).toBe(true); // 右下角
  });

  it("rejects points outside", () => {
    const rect = { x: 100, y: 100, width: 60, height: 40 };
    expect(rectContainsPoint(rect, 99, 120)).toBe(false);
    expect(rectContainsPoint(rect, 161, 120)).toBe(false);
    expect(rectContainsPoint(rect, 130, 99)).toBe(false);
    expect(rectContainsPoint(rect, 130, 141)).toBe(false);
  });
});

describe("normalizeRect", () => {
  it("handles dragging in any direction", () => {
    expect(normalizeRect(100, 50, 40, 90)).toEqual({ x: 40, y: 50, width: 60, height: 40 });
    expect(normalizeRect(0, 0, 0, 0)).toEqual({ x: 0, y: 0, width: 0, height: 0 });
  });
});

describe("clampRect", () => {
  it("clips rects dragged past the viewport edges", () => {
    // 起点钳回视口原点，宽高钳回剩余空间（矩形右/下缘远超视口 → 铺满）。
    expect(clampRect({ x: -10, y: -5, width: 200, height: 200 }, 100, 80)).toEqual({
      x: 0,
      y: 0,
      width: 100,
      height: 80,
    });
    // 完全在视口外：起点钳到边缘后宽度归零。
    expect(clampRect({ x: 500, y: 500, width: 20, height: 20 }, 100, 80).width).toBe(0);
  });
});

describe("cssToImageRect", () => {
  it("maps css selection to image pixels with rounding", () => {
    // 1920 帧铺 1536 css 视口（1.25 dpr）：1 css px = 1.25 图像 px。
    const image = cssToImageRect(
      { x: 8, y: 8, width: 80, height: 40 },
      1920,
      1080,
      1536,
      864,
    );
    expect(image).toEqual({ x: 10, y: 10, width: 100, height: 50 });
  });

  it("clamps the crop inside the frame", () => {
    const image = cssToImageRect(
      { x: 1500, y: 800, width: 100, height: 100 },
      1920,
      1080,
      1536,
      864,
    );
    expect(image).toEqual({ x: 1875, y: 1000, width: 45, height: 80 });
  });

  it("rejects empty selections and degenerate viewports", () => {
    expect(cssToImageRect({ x: 0, y: 0, width: 0, height: 10 }, 100, 100, 100, 100)).toBeNull();
    expect(cssToImageRect({ x: 0, y: 0, width: 10, height: 0 }, 100, 100, 100, 100)).toBeNull();
    expect(cssToImageRect({ x: 0, y: 0, width: 5, height: 5 }, 0, 100, 100, 100)).toBeNull();
  });
});

describe("placeActionBar", () => {
  it("prefers below the selection, flips above near the bottom edge", () => {
    const below = placeActionBar({ x: 100, y: 100, width: 50, height: 50 }, 200, 40, 800, 600);
    expect(below).toEqual({ x: 100, y: 162 });
    const above = placeActionBar({ x: 100, y: 520, width: 50, height: 50 }, 200, 40, 800, 600);
    expect(above).toEqual({ x: 100, y: 468 });
  });

  it("clamps horizontally inside the viewport", () => {
    const right = placeActionBar({ x: 750, y: 100, width: 40, height: 40 }, 200, 40, 800, 600);
    expect(right.x).toBe(592); // 800 - 200 - 8
    const left = placeActionBar({ x: -20, y: 100, width: 40, height: 40 }, 200, 40, 800, 600);
    expect(left.x).toBe(8);
  });
});

describe("pinDisplaySize", () => {
  it("starts at natural size and clamps zoom bounds", () => {
    expect(pinDisplaySize(800, 600, 1, 4000, 3000)).toEqual({ width: 800, height: 600 });
    expect(pinDisplaySize(800, 600, 10, 4000, 3000).width).toBe(4000); // zoom 上限 8 → 6400 → 再钳 maxW
    expect(pinDisplaySize(800, 600, 0.001, 4000, 3000).width).toBeGreaterThanOrEqual(40);
  });

  it("clamps to max viewport and absolute caps", () => {
    expect(pinDisplaySize(8000, 6000, 1, 1000, 1000)).toEqual({ width: 1000, height: 750 });
    expect(pinDisplaySize(0, 0, 1, 1000, 1000)).toEqual({ width: 120, height: 90 });
  });
});
