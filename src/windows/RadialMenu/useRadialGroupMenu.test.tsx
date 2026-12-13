// @vitest-environment jsdom
// useRadialGroupMenu 回归：openResourceGroupMenu 播种默认全折叠（下钻子树
// 范围）+ 清词、搜索态过滤命中保祖先链强制展开（不写折叠集合）、清词恢复
// 折叠记忆、toggle 展开、close 清词关面板。下拉状态机收口本 hook。
import { act, renderHook } from "@testing-library/react";
import { useRef, useState } from "react";
import { describe, expect, it } from "vitest";
import { useRadialGroupMenu } from "./useRadialGroupMenu";
import type { ResourceFolder } from "../../types";

// jsdom 无 requestAnimationFrame：同步执行一帧（定位测量 effect 用）。
if (!globalThis.requestAnimationFrame) {
  globalThis.requestAnimationFrame = ((cb: FrameRequestCallback) => {
    cb(0);
    return 0;
  }) as typeof requestAnimationFrame;
}
if (!globalThis.cancelAnimationFrame) {
  globalThis.cancelAnimationFrame = (() => {}) as typeof cancelAnimationFrame;
}

const subtree: ResourceFolder = {
  name: "镜头产出",
  path: "镜头产出",
  count: 5,
  children: [
    {
      name: "1021",
      path: "镜头产出/1021",
      count: 2,
      children: [
        { name: "三大行为", path: "镜头产出/1021/三大行为", count: 1, children: [] },
        { name: "之前很贵", path: "镜头产出/1021/之前很贵", count: 1, children: [] },
      ],
    },
    { name: "你居然骗我", path: "镜头产出/你居然骗我", count: 1, children: [] },
    {
      name: "1022",
      path: "镜头产出/1022",
      count: 1,
      children: [{ name: "收官", path: "镜头产出/1022/收官", count: 1, children: [] }],
    },
  ],
};

function useHarness(groups: ResourceFolder[]) {
  const [collapsed, setCollapsed] = useState<string[]>([]);
  const [path, setPath] = useState<string | null>(null);
  const [, setPosition] = useState<{ left: number; top: number } | null>(null);
  const anchorRef = useRef<HTMLButtonElement | null>(null);
  const menuRef = useRef<HTMLDivElement | null>(null);
  return useRadialGroupMenu({
    resourceGroups: [{ name: "", path: "", count: 0, children: [] }, ...groups],
    resourceGroupMenuPath: path,
    collapsedGroupPaths: collapsed,
    setCollapsedGroupPaths: setCollapsed,
    setResourceGroupMenuPath: setPath,
    setResourceGroupMenuPosition: setPosition,
    resourceGroupMenuRef: menuRef,
    resourceGroupMenuAnchorRef: anchorRef,
  });
}

const rowPaths = (items: Array<{ folder: ResourceFolder }>) => items.map(({ folder }) => folder.path);

describe("useRadialGroupMenu", () => {
  it("open 播种子树默认全折叠 + 清词；常态行不含被折叠分组的子级", () => {
    const { result } = renderHook(() => useHarness([subtree]));
    act(() => {
      result.current.openResourceGroupMenu(subtree, null as unknown as HTMLButtonElement);
    });
    // 播种 = 子树内所有有子级的路径；收口后重开干净态也由 open 内清词承担。
    expect(result.current.resourceGroupMenuFolder?.path).toBe("镜头产出");
    expect(rowPaths(result.current.resourceGroupMenuItems)).toEqual([
      "镜头产出",
      "镜头产出/1021",
      "镜头产出/你居然骗我",
      "镜头产出/1022",
    ]);
  });

  it("toggle 展开后子级行出现", () => {
    const { result } = renderHook(() => useHarness([subtree]));
    act(() => {
      result.current.openResourceGroupMenu(subtree, null as unknown as HTMLButtonElement);
    });
    act(() => {
      result.current.toggleResourceGroupCollapsed("镜头产出/1021");
    });
    expect(rowPaths(result.current.resourceGroupMenuItems)).toEqual([
      "镜头产出",
      "镜头产出/1021",
      "镜头产出/1021/三大行为",
      "镜头产出/1021/之前很贵",
      "镜头产出/你居然骗我",
      "镜头产出/1022",
    ]);
  });

  it("搜索态命中保祖先链强制展开、不写折叠集合；清词恢复折叠记忆", () => {
    const { result } = renderHook(() => useHarness([subtree]));
    act(() => {
      result.current.openResourceGroupMenu(subtree, null as unknown as HTMLButtonElement);
    });
    act(() => {
      result.current.setGroupSearchQuery("三大");
    });
    // 1021 在折叠集合里，搜索态仍展开出命中子级。
    expect(rowPaths(result.current.resourceGroupMenuItems)).toEqual([
      "镜头产出",
      "镜头产出/1021",
      "镜头产出/1021/三大行为",
    ]);
    act(() => {
      result.current.setGroupSearchQuery("");
    });
    // 清词即恢复折叠驱动渲染，搜索不污染折叠集合。
    expect(rowPaths(result.current.resourceGroupMenuItems)).toEqual([
      "镜头产出",
      "镜头产出/1021",
      "镜头产出/你居然骗我",
      "镜头产出/1022",
    ]);
  });

  it("close 关面板并清词；重开是干净的默认态", () => {
    const { result } = renderHook(() => useHarness([subtree]));
    act(() => {
      result.current.openResourceGroupMenu(subtree, null as unknown as HTMLButtonElement);
    });
    act(() => {
      result.current.setGroupSearchQuery("1021");
    });
    act(() => {
      result.current.closeResourceGroupMenu();
    });
    expect(result.current.resourceGroupMenuFolder).toBeNull();
    expect(result.current.groupSearchQuery).toBe("");
    // 重开：播种的折叠集合重新生效（上次展开/搜索零残留）。
    act(() => {
      result.current.openResourceGroupMenu(subtree, null as unknown as HTMLButtonElement);
    });
    act(() => {
      result.current.setGroupSearchQuery("三大");
    });
    expect(rowPaths(result.current.resourceGroupMenuItems)).toEqual([
      "镜头产出",
      "镜头产出/1021",
      "镜头产出/1021/三大行为",
    ]);
  });
});
