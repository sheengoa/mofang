// @vitest-environment jsdom
// 资源分组下拉三件套回归（与新建窗口分组下拉同口径）：默认全折叠、
// 搜索命中祖先链自动展开 + 高亮、清词恢复折叠、无命中空态、Esc 两段式
// 清词（IME 合成不拦）。组件纯渲染，过滤/播种逻辑收口 useRadialGroupMenu。
import { fireEvent, render, screen } from "@testing-library/react";
import { createRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../i18n";
import ResourceGroupDropdown from "./ResourceGroupDropdown";
import type { ResourceFolder } from "../../types";

afterEach(() => {
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

// 分组树仿真实形态：下钻根（渲染为「全部文件」根行）+ 两层子级。
const subtree: ResourceFolder = {
  name: "镜头产出",
  path: "镜头产出",
  count: 9,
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

interface RenderOptions {
  items: Array<{ folder: ResourceFolder; depth: number }>;
  collapsedPaths?: string[];
  searchQuery?: string;
}

function renderDropdown(options: RenderOptions) {
  const onSearchChange = vi.fn();
  const onToggleCollapsed = vi.fn();
  const onSwitch = vi.fn();
  render(
    <ResourceGroupDropdown
      panelRef={createRef<HTMLDivElement>()}
      position={{ left: 10, top: 10 }}
      items={options.items}
      collapsedPaths={options.collapsedPaths ?? []}
      searchQuery={options.searchQuery ?? ""}
      onSearchChange={onSearchChange}
      activePath={null}
      onToggleCollapsed={onToggleCollapsed}
      onSwitch={onSwitch}
    />,
  );
  return { onSearchChange, onToggleCollapsed, onSwitch };
}

const rowTexts = () =>
  Array.from(document.querySelectorAll(".radial-menu-resource-group-menu-item span")).map(
    (span) => span.textContent,
  );

describe("ResourceGroupDropdown", () => {
  it("折叠集合内的分组只保留自身一行，子级不产生行", () => {
    renderDropdown({
      items: [
        { folder: subtree, depth: 0 },
        { folder: subtree.children[0], depth: 1 },
        { folder: subtree.children[1], depth: 1 },
        { folder: subtree.children[2], depth: 1 },
      ],
      collapsedPaths: ["镜头产出/1021"],
    });
    const texts = rowTexts();
    expect(texts).toContain("全部文件");
    expect(texts).toContain("1021");
    expect(texts).toContain("你居然骗我");
    expect(texts).not.toContain("三大行为");
    expect(texts).not.toContain("之前很贵");
  });

  it("搜索态渲染 hook 过滤后的行（折叠集合不生效）并高亮命中", () => {
    // 过滤（命中保祖先链）在 useRadialGroupMenu，组件只收过滤结果；
    // 组件层契约 = 搜索态下 collapsedPaths 不再隐藏行 + 命中高亮。
    renderDropdown({
      items: [
        { folder: subtree, depth: 0 },
        { folder: subtree.children[0], depth: 1 },
        { folder: subtree.children[0].children[0], depth: 2 },
      ],
      collapsedPaths: ["镜头产出/1021"],
      searchQuery: "三大",
    });
    const texts = rowTexts();
    expect(texts).toEqual(["全部文件", "1021", "三大行为"]);
    // 命中文本带高亮标记。
    const marks = Array.from(document.querySelectorAll("mark")).map((mark) => mark.textContent);
    expect(marks).toContain("三大");
  });

  it("搜索无命中渲染空态行", () => {
    renderDropdown({
      items: [],
      searchQuery: "不存在",
    });
    expect(screen.getByText("未找到匹配的分组")).toBeTruthy();
  });

  it("Esc 有词清词（onSearchChange 空串），IME 合成中不拦", () => {
    const { onSearchChange } = renderDropdown({ items: [], searchQuery: "1021" });
    const input = document.querySelector<HTMLInputElement>(".radial-menu-group-dropdown-search")!;
    fireEvent.keyDown(input, { key: "Escape" });
    expect(onSearchChange).toHaveBeenCalledWith("");
    onSearchChange.mockClear();
    fireEvent.keyDown(input, { key: "Escape", isComposing: true });
    expect(onSearchChange).not.toHaveBeenCalled();
  });

  it("无词 Esc 不拦（冒泡留给外层关下拉），搜索框常驻可聚焦", () => {
    const { onSearchChange } = renderDropdown({ items: [], searchQuery: "" });
    const input = document.querySelector<HTMLInputElement>(".radial-menu-group-dropdown-search")!;
    expect(input).toBeTruthy();
    fireEvent.keyDown(input, { key: "Escape" });
    expect(onSearchChange).not.toHaveBeenCalled();
  });
});
