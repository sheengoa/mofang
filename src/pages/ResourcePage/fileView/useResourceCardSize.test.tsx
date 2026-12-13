// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, renderHook } from "@testing-library/react";
import { act } from "react";
import { useResourceCardSize } from "./useResourceCardSize";

describe("useResourceCardSize", () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("即时值取草稿，防抖 400ms 后落设置", () => {
    const setResourceCardSize = vi.fn();
    const { result, rerender } = renderHook(
      ({ persisted }: { persisted: number }) => useResourceCardSize(persisted, setResourceCardSize),
      { initialProps: { persisted: 320 } },
    );
    expect(result.current.cardSize).toBe(320);

    act(() => result.current.handleCardSizeChange(280));
    expect(result.current.cardSize).toBe(280);
    expect(setResourceCardSize).not.toHaveBeenCalled();

    act(() => vi.advanceTimersByTime(400));
    expect(setResourceCardSize).toHaveBeenCalledTimes(1);
    expect(setResourceCardSize).toHaveBeenCalledWith(280);

    // 设置落库回流（store 更新 persisted）后仍以草稿优先，直到草稿被清。
    rerender({ persisted: 280 });
    expect(result.current.cardSize).toBe(280);
  });

  it("拖动中连续变更只落最后一次；卸载清掉待落盘计时器", () => {
    const setResourceCardSize = vi.fn();
    const { result, unmount } = renderHook(() => useResourceCardSize(320, setResourceCardSize));
    act(() => result.current.handleCardSizeChange(300));
    act(() => vi.advanceTimersByTime(200));
    act(() => result.current.handleCardSizeChange(260));
    act(() => vi.advanceTimersByTime(200));
    expect(setResourceCardSize).not.toHaveBeenCalled();

    unmount();
    act(() => vi.advanceTimersByTime(400));
    expect(setResourceCardSize).not.toHaveBeenCalled();
  });
});
