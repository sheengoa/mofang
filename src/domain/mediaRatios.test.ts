import { describe, expect, it, vi, beforeEach } from "vitest";
import {
  clampPreviewRatio,
  getMediaRatio,
  mediaRatioKey,
  PREVIEW_RATIO_MAX,
  PREVIEW_RATIO_MIN,
  rememberMediaRatio,
  subscribeMediaRatios,
} from "./mediaRatios";

describe("mediaRatioKey", () => {
  it("为无版本路径返回路径本身", () => {
    expect(mediaRatioKey("a/b.png")).toBe("a/b.png");
  });

  it("版本缺省（null/undefined）与有版本值键不同", () => {
    expect(mediaRatioKey("a.png", null)).toBe("a.png");
    expect(mediaRatioKey("a.png", "171")).toBe("a.png\u0000171");
  });
});

describe("rememberMediaRatio / getMediaRatio", () => {
  beforeEach(() => {
    // 进程内缓存跨用例共享，先清场防串扰（无公开清理入口，写同键覆盖）。
    rememberMediaRatio("key-a", 160, 100);
  });

  it("存取宽高比", () => {
    expect(getMediaRatio("key-a")).toBe(1.6);
  });

  it("未测量键返回 null", () => {
    expect(getMediaRatio("key-unknown")).toBeNull();
  });

  it("非法宽高被忽略（0/负数/非有限）", () => {
    rememberMediaRatio("key-bad", 0, 100);
    rememberMediaRatio("key-bad", -3, 100);
    rememberMediaRatio("key-bad", Number.NaN, 100);
    rememberMediaRatio("key-bad", Number.POSITIVE_INFINITY, 100);
    expect(getMediaRatio("key-bad")).toBeNull();
  });

  it("空键被忽略", () => {
    rememberMediaRatio("", 100, 100);
    expect(getMediaRatio("")).toBeNull();
  });

  it("比例变化才通知订阅者，相同比例静默", () => {
    const listener = vi.fn();
    const unsubscribe = subscribeMediaRatios(listener);
    rememberMediaRatio("key-a", 160, 100); // 同比例 1.6 → 不通知
    rememberMediaRatio("key-a", 320, 100); // 变为 3.2 → 通知
    unsubscribe();
    rememberMediaRatio("key-a", 800, 100); // 已退订 → 不再收到
    expect(listener).toHaveBeenCalledTimes(1);
  });
});

describe("clampPreviewRatio", () => {
  it("常规比例原样保留", () => {
    expect(clampPreviewRatio(1.6)).toBe(1.6);
    expect(clampPreviewRatio(9 / 16)).toBeGreaterThan(PREVIEW_RATIO_MIN);
  });

  it("超高素材钳到下限（1/2.1）", () => {
    expect(clampPreviewRatio(0.3)).toBeCloseTo(PREVIEW_RATIO_MIN);
  });

  it("超宽素材钳到上限（3）", () => {
    expect(clampPreviewRatio(5)).toBe(PREVIEW_RATIO_MAX);
  });

  it("非法输入回退方形", () => {
    expect(clampPreviewRatio(0)).toBe(1);
    expect(clampPreviewRatio(Number.NaN)).toBe(1);
  });
});
