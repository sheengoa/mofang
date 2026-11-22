import { describe, expect, it } from "vitest";
import {
  CARD_HEIGHT_FOOTER_ESTIMATE,
  computeResourceColumnCount,
  packResourceColumnsByHeight,
  resourcePreviewRatio,
  restoreInterleavedOrder,
  splitResourceColumns,
} from "./cardGrid";

describe("splitResourceColumns", () => {
  it("交错分配：第 i 项落第 i%count 列（双列按行阅读 = 时间序）", () => {
    const [c0, c1] = splitResourceColumns(["a", "b", "c", "d", "e"], 2);
    expect(c0).toEqual(["a", "c", "e"]);
    expect(c1).toEqual(["b", "d"]);
  });

  it("四列：DOM 序（列主序）为 1,5,2,6,3,7,4,8", () => {
    expect(splitResourceColumns([1, 2, 3, 4, 5, 6, 7, 8], 4).flat()).toEqual([
      1, 5, 2, 6, 3, 7, 4, 8,
    ]);
  });

  it("列数钳制：非法值回退 1 列、小数向下取整", () => {
    expect(splitResourceColumns(["a", "b"], 0)).toEqual([["a", "b"]]);
    expect(splitResourceColumns(["a", "b"], 1.6)).toEqual([["a", "b"]]);
    expect(splitResourceColumns(["a", "b"], 2.9)).toEqual([["a"], ["b"]]);
  });
});

describe("restoreInterleavedOrder", () => {
  const logical = ["a", "b", "c", "d", "e"];

  // 语义不变量：还原后的逻辑序重新分列展平 = 拖拽后的 DOM 序。
  // （5 项 2 列的槽位映射：L0→槽0、L1→槽3、L2→槽1、L3→槽4、L4→槽2。）
  function expectRoundTrip(basis: string[], dom: string[], count: number) {
    const result = restoreInterleavedOrder(basis, dom, count);
    expect(splitResourceColumns(result, count).flat()).toEqual(dom);
    return result;
  }

  it("DOM 序未变 → 逻辑序原样返回（拖拽无位移不提交）", () => {
    const dom = splitResourceColumns(logical, 2).flat();
    expect(restoreInterleavedOrder(logical, dom, 2)).toEqual(logical);
  });

  it("同列内相邻交换（DOM 槽位 0↔2）：a 移到列 0 末行", () => {
    // domBefore = [a,c,e,b,d]；交换槽 0/2 → [e,c,a,b,d]
    const dom = ["e", "c", "a", "b", "d"];
    // 槽0=e→L0、槽2=a→L4、其余不动 → [e,b,c,d,a]
    expect(expectRoundTrip(logical, dom, 2)).toEqual(["e", "b", "c", "d", "a"]);
  });

  it("跨列交换（DOM 槽位 0↔1，两列首项对调）：逻辑序 a↔c", () => {
    const dom = ["c", "a", "e", "b", "d"];
    expect(expectRoundTrip(logical, dom, 2)).toEqual(["c", "b", "a", "d", "e"]);
  });

  it("拖到末尾：a 移到 DOM 末位，逻辑序正确还原", () => {
    // domBefore = [a,c,e,b,d]；把 a 拖到末尾 → [c,e,b,d,a]
    const dom = ["c", "e", "b", "d", "a"];
    expect(expectRoundTrip(logical, dom, 2)).toEqual(["c", "d", "e", "a", "b"]);
  });

  it("四列跨列拖拽：槽 1↔2（列 0 末项与列 1 首项对调）→ 逻辑序 2↔5", () => {
    const logical8 = ["1", "2", "3", "4", "5", "6", "7", "8"];
    // domBefore(4 列) = [1,5,2,6,3,7,4,8]；交换槽 1/2 → [1,2,5,6,3,7,4,8]
    const dom = ["1", "2", "5", "6", "3", "7", "4", "8"];
    expect(expectRoundTrip(logical8, dom, 4)).toEqual(["1", "5", "3", "4", "2", "6", "7", "8"]);
  });

  it("domAfter 缺尾（拖拽中被裁剪的渲染序）：缺失槽位的逻辑项保持原位", () => {
    const dom = ["c", "a"];
    // a 的原 DOM 槽 0 → domAfter[0]=c；b 槽 3 超界 → 保持 b；c 槽 1 → domAfter[1]=a
    expect(restoreInterleavedOrder(logical, dom, 2)).toEqual(["c", "b", "a", "d", "e"]);
  });

  it("恒等性质：任意列数下，DOM 序 = 分列展平序时结果恒等于逻辑序", () => {
    for (let count = 2; count <= 5; count++) {
      const logical12 = Array.from({ length: 12 }, (_, i) => `id-${i}`);
      expect(restoreInterleavedOrder(logical12, splitResourceColumns(logical12, count).flat(), count)).toEqual(logical12);
    }
  });
});

describe("computeResourceColumnCount", () => {
  it("窄宽降单列、按最小列宽增长、上限 5 列；非法宽度回退 2", () => {
    expect(computeResourceColumnCount(100, 300)).toBe(1);
    // (940+10)/(300+10) → 3 列
    expect(computeResourceColumnCount(940, 300)).toBe(3);
    expect(computeResourceColumnCount(5000, 300)).toBe(5);
    expect(computeResourceColumnCount(0, 300)).toBe(2);
    expect(computeResourceColumnCount(Number.NaN, 300)).toBe(2);
  });
});

describe("packResourceColumnsByHeight", () => {
  const heightOf = (h: number) => () => h;

  it("最短列优先：高卡摊到两列、矮卡垫给矮列，列收尾高差远小于轮流分配", () => {
    // 三张竖版视频(600) + 三张横图(180)：轮流分配 = [600+600+180, 600+180+180]
    // → 高差 420；最短列优先 = [600+600, 600+180×3] → 高差 60。
    const items = ["v1", "v2", "v3", "p1", "p2", "p3"];
    const columns = packResourceColumnsByHeight(items, 2, (item) =>
      item.startsWith("v") ? 600 : 180,
    );
    expect(columns[0]).toEqual(["v1", "v3"]);
    expect(columns[1]).toEqual(["v2", "p1", "p2", "p3"]);
    const heights = columns.map((column) => column.reduce((sum, item) => sum + (item.startsWith("v") ? 600 : 180), 0));
    expect(heights[0] - heights[1]).toBe(60);
  });

  it("均匀高度序列退化为等数量交错（并列取最左列，与 splitResourceColumns 同构）", () => {
    const items = ["a", "b", "c", "d", "e"];
    expect(packResourceColumnsByHeight(items, 2, heightOf(300)).flat()).toEqual(
      splitResourceColumns(items, 2).flat(),
    );
  });

  it("列内保持时间序（单列顺序不变）；列数钳到 ≥1", () => {
    const items = ["a", "b", "c"];
    const single = packResourceColumnsByHeight(items, 1, heightOf(500));
    expect(single).toEqual([["a", "b", "c"]]);
    expect(packResourceColumnsByHeight(items, 0, heightOf(500))).toEqual([["a", "b", "c"]]);
    expect(packResourceColumnsByHeight(items, 2.9, heightOf(500))).toEqual([["a", "c"], ["b"]]);
  });

  it("估算非法（NaN/负数/零）按 300 兜底计重", () => {
    const columns = packResourceColumnsByHeight(["x", "y", "z", "w"], 2, (item) =>
      item === "x" ? Number.NaN : item === "y" ? -5 : item === "z" ? 0 : 300,
    );
    // x/y/z 都按 300 计重 → [x(300)+z(300)] / [y(300)+w(300)] 高差 0
    expect(columns[0]).toEqual(["x", "z"]);
    expect(columns[1]).toEqual(["y", "w"]);
  });

  it("估算含信息区常量：纯预览高度差被整体计重，不把列压成纯预览", () => {
    // 320/1.6=200 预览 + 72 信息区 = 272/卡；4 卡 2 列 → 每列 544
    const columns = packResourceColumnsByHeight(["a", "b", "c", "d"], 2, () => 320 / 1.6 + CARD_HEIGHT_FOOTER_ESTIMATE);
    expect(columns[0]).toEqual(["a", "c"]);
    expect(columns[1]).toEqual(["b", "d"]);
  });
});

describe("resourcePreviewRatio", () => {
  it("非原生比例排布返回 null（走各自 CSS 统一 16:10）", () => {
    expect(resourcePreviewRatio(false, "image", 1.5)).toBeNull();
    expect(resourcePreviewRatio(false, "text", null)).toBeNull();
  });

  it("媒体卡：实测命中按钳制值，未测回退 1.6（与 CSS 16:10 同值）", () => {
    expect(resourcePreviewRatio(true, "image", null)).toBe(1.6);
    expect(resourcePreviewRatio(true, "video", null)).toBe(1.6);
    expect(resourcePreviewRatio(true, "image", 9 / 16)).toBe(9 / 16);
    // 超高钳下限 1/2.1、超宽钳上限 3
    expect(resourcePreviewRatio(true, "image", 1 / 5)).toBe(1 / 2.1);
    expect(resourcePreviewRatio(true, "video", 6)).toBe(3);
  });

  it("非媒体卡按内容价值定档；未知类型回退 null", () => {
    expect(resourcePreviewRatio(true, "text", null)).toBe(0.8);
    expect(resourcePreviewRatio(true, "audio", null)).toBe(1);
    expect(resourcePreviewRatio(true, "file", null)).toBe(1.3);
    expect(resourcePreviewRatio(true, "unknown", null)).toBeNull();
  });
});
