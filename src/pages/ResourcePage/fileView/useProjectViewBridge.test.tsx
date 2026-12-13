// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, renderHook } from "@testing-library/react";
import { act } from "react";
import { useProjectViewBridge } from "./useProjectViewBridge";

type BridgeProps = Parameters<typeof useProjectViewBridge>[0];

const base: BridgeProps = {
  projectView: "file",
  search: "",
  setSearch: () => {},
  searchResultCount: 0,
  runProjectSearch: () => {},
  clearProjectSearch: () => {},
  onSelectResourceGroup: () => {},
  locateRequest: null,
};

describe("useProjectViewBridge", () => {
  beforeEach(() => {
    // 默认 toFake 连 queueMicrotask 一起替换，React 的 effect 冲刷（microtask）
    // 永远不跑——只伪造计时器本体。
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout", "setInterval", "clearInterval"] });
  });
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("文件视图清空工程结果；工程视图搜索 300ms 防抖联动且只联动最后一次", () => {
    const runProjectSearch = vi.fn();
    const clearProjectSearch = vi.fn();
    const { rerender } = renderHook(
      (props: BridgeProps) => useProjectViewBridge(props),
      { initialProps: { ...base, projectView: "project", search: "", runProjectSearch, clearProjectSearch } },
    );
    expect(runProjectSearch).not.toHaveBeenCalled();

    // 文件视图 + 有工程结果残留：立即清空。
    rerender({ ...base, projectView: "file", searchResultCount: 3, runProjectSearch, clearProjectSearch });
    expect(clearProjectSearch).toHaveBeenCalledTimes(1);
    expect(clearProjectSearch).toHaveBeenCalledWith("");

    // 工程视图：搜索词变化要等 300ms 防抖。
    rerender({ ...base, projectView: "project", search: "剧本", searchResultCount: 0, runProjectSearch, clearProjectSearch });
    expect(runProjectSearch).not.toHaveBeenCalledWith("剧本");
    act(() => vi.advanceTimersByTime(300));
    expect(runProjectSearch).toHaveBeenCalledWith("剧本");

    // 停稳前连续变更：只联动最后一次。
    rerender({ ...base, projectView: "project", search: "剧本分", searchResultCount: 0, runProjectSearch, clearProjectSearch });
    act(() => vi.advanceTimersByTime(200));
    rerender({ ...base, projectView: "project", search: "剧本分镜", searchResultCount: 0, runProjectSearch, clearProjectSearch });
    act(() => vi.advanceTimersByTime(300));
    expect(runProjectSearch).toHaveBeenLastCalledWith("剧本分镜");
  });

  it("locateRequest：定位 path 首段分组并按文件名词干过滤", () => {
    const onSelectResourceGroup = vi.fn();
    const setSearch = vi.fn();
    renderHook(
      (props: BridgeProps) => useProjectViewBridge(props),
      { initialProps: { ...base, onSelectResourceGroup, setSearch, locateRequest: { path: "角色库/主角立绘.png" } } },
    );
    expect(onSelectResourceGroup).toHaveBeenCalledWith("角色库");
    expect(setSearch).toHaveBeenCalledWith("主角立绘");

    // 库根文件（path 无斜杠）：首段即文件名（随后由页面的分组校验 effect
    // 弹回「全部」）；有扩展名的词干去扩展名。
    onSelectResourceGroup.mockClear();
    setSearch.mockClear();
    renderHook(
      (props: BridgeProps) => useProjectViewBridge(props),
      { initialProps: { ...base, onSelectResourceGroup, setSearch, locateRequest: { path: "说明.md" } } },
    );
    expect(onSelectResourceGroup).toHaveBeenLastCalledWith("说明.md");
    expect(setSearch).toHaveBeenLastCalledWith("说明");
  });
});
