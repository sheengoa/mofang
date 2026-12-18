import { describe, expect, it } from "vitest";
import { beginPenStroke, commitShapeStroke, type Stroke } from "./markupModel";
import { drawStroke } from "./markupRender";

/** 记录型 2D 上下文：方法调用名+参数与属性赋值全部留痕，供断言。 */
function recordingCtx() {
  const calls: Array<[string, ...unknown[]]> = [];
  const ctx = {
    strokeStyle: "",
    fillStyle: "",
    lineWidth: 0,
    lineCap: "",
    lineJoin: "",
    save: () => calls.push(["save"]),
    restore: () => calls.push(["restore"]),
    beginPath: () => calls.push(["beginPath"]),
    closePath: () => calls.push(["closePath"]),
    moveTo: (x: number, y: number) => calls.push(["moveTo", x, y]),
    lineTo: (x: number, y: number) => calls.push(["lineTo", x, y]),
    rect: (x: number, y: number, w: number, h: number) => calls.push(["rect", x, y, w, h]),
    ellipse: (cx: number, cy: number, rx: number, ry: number) => calls.push(["ellipse", cx, cy, rx, ry]),
    stroke: () => calls.push(["stroke"]),
    fill: () => calls.push(["fill"]),
    clearRect: () => calls.push(["clearRect"]),
  } as unknown as CanvasRenderingContext2D;
  return { ctx: ctx, calls };
}

describe("drawStroke", () => {
  it("draws rect with stroke color/width via a rect path", () => {
    const { ctx, calls } = recordingCtx();
    const stroke = commitShapeStroke("rect", "#e03131", 4, 10, 20, 110, 120);
    drawStroke(ctx, stroke);
    expect(ctx.strokeStyle).toBe("#e03131");
    expect(ctx.lineWidth).toBe(4);
    expect(calls).toContainEqual(["rect", 10, 20, 100, 100]);
    expect(calls).toContainEqual(["stroke"]);
  });

  it("draws ellipse centered on the drag bounds", () => {
    const { ctx, calls } = recordingCtx();
    drawStroke(ctx, commitShapeStroke("ellipse", "#fff", 9, 0, 0, 100, 60));
    expect(calls).toContainEqual(["ellipse", 50, 30, 50, 30]);
  });

  it("draws arrow body plus filled head near the end point", () => {
    const { ctx, calls } = recordingCtx();
    drawStroke(ctx, commitShapeStroke("arrow", "#1971c2", 4, 0, 0, 100, 0));
    expect(calls).toContainEqual(["moveTo", 0, 0]);
    expect(calls).toContainEqual(["lineTo", 100, 0]);
    expect(calls).toContainEqual(["fill"]);
    // 头部三角的顶点落在终点上（第二个 moveTo）。
    const moveTos = calls.filter(([name]) => name === "moveTo");
    expect(moveTos).toContainEqual(["moveTo", 100, 0]);
  });

  it("draws pen polyline through every sample", () => {
    const { ctx, calls } = recordingCtx();
    const stroke: Stroke = beginPenStroke("#f08c00", 4, 1, 1);
    stroke.points.push({ x: 5, y: 5 }, { x: 9, y: 2 });
    drawStroke(ctx, stroke);
    expect(calls).toContainEqual(["moveTo", 1, 1]);
    expect(calls).toContainEqual(["lineTo", 5, 5]);
    expect(calls).toContainEqual(["lineTo", 9, 2]);
  });
});
