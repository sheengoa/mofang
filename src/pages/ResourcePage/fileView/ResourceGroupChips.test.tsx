// @vitest-environment jsdom
// 主窗口资源页分组下拉三件套回归（与径向菜单/新建窗口同口径）：打开即
// 播种默认全折叠、根行（全部文件）无折叠死占位贴左、搜索命中祖先链自动
// 展开 + 高亮（无视折叠集合）、无命中空态、Esc 有词清词（IME 合成不拦）。
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../../i18n";
import ResourceGroupChips from "./ResourceGroupChips";
import type { ResourceFolder } from "../../../types";

afterEach(() => {
  // vitest 未开 globals，testing-library 的自动 cleanup 不生效。只清
  // innerHTML 不卸载组件：effect 挂的 rAF / window 监听随文件环境一起被
  // 拆（Linux worker 上拆除先于挂起回调——回调触到已卸下的 window，
  // ReferenceError 记为未处理错误，vitest 直接红；CI 首跑实测）。显式
  // 卸载让 effect 清理函数先跑。
  cleanup();
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

// 分组树仿真实形态：顶层分组带两层子级（name 为末级目录名，与后端
// resource_folder_tree 同构）。
const groups: ResourceFolder[] = [
  { name: "", path: "", count: 1, children: [] },
  {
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
      {
        name: "1022",
        path: "镜头产出/1022",
        count: 1,
        children: [{ name: "收官", path: "镜头产出/1022/收官", count: 1, children: [] }],
      },
    ],
  },
  { name: "人物抠图", path: "人物抠图", count: 3, children: [] },
];

function renderChips() {
  const onSelectGroup = vi.fn();
  render(
    <ResourceGroupChips
      groups={groups}
      selectedGroup={null}
      onSelectGroup={onSelectGroup}
      onReorderGroups={() => {}}
      onManageGroups={() => {}}
    />,
  );
  return { onSelectGroup };
}

const openMenu = () => {
  const chevron = document.querySelector<HTMLButtonElement>(".resource-group-chevron")!;
  expect(chevron).toBeTruthy();
  fireEvent.click(chevron);
};

const rowTexts = () =>
  Array.from(document.querySelectorAll(".resource-group-menu-item span")).map(
    (span) => span.textContent,
  );

describe("ResourceGroupChips 分组下拉", () => {
  it("打开即播种默认全折叠：子级行不可见，根行无折叠死占位", () => {
    renderChips();
    openMenu();

    // 根行 + 两个顶层子组可见；孙级（三大行为/之前很贵/收官）折叠不可见。
    expect(rowTexts()).toEqual(["全部文件", "1021", "1022"]);
    // 根行（全部文件）不渲染折叠占位按钮——贴左无死边距；子行有。
    const entries = Array.from(document.querySelectorAll(".resource-group-menu-entry"));
    expect(entries[0].querySelector(".resource-group-twist")).toBeNull();
    expect(entries[1].querySelector(".resource-group-twist")).toBeTruthy();
    // 重开（关闭再点 chevron）同样是干净的默认折叠态。
    fireEvent.click(document.querySelector<HTMLButtonElement>(".resource-group-chevron")!);
    expect(document.querySelector(".resource-group-dropdown")).toBeNull();
    openMenu();
    expect(rowTexts()).toEqual(["全部文件", "1021", "1022"]);
  });

  it("toggle 展开后子级行出现", () => {
    renderChips();
    openMenu();
    const twists = Array.from(document.querySelectorAll<HTMLButtonElement>(".resource-group-twist"))
      .filter((button) => !button.disabled);
    expect(twists.length).toBe(2);
    fireEvent.click(twists[0]);
    expect(rowTexts()).toEqual(["全部文件", "1021", "三大行为", "之前很贵", "1022"]);
  });

  it("搜索命中孙级：祖先链自动展开渲染（无视折叠集合）并高亮", () => {
    renderChips();
    openMenu();
    const input = document.querySelector<HTMLInputElement>(".resource-group-dropdown-search")!;
    const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!;
    setter.call(input, "三大");
    input.dispatchEvent(new Event("input", { bubbles: true }));

    expect(rowTexts()).toEqual(["全部文件", "1021", "三大行为"]);
    const marks = Array.from(document.querySelectorAll("mark")).map((mark) => mark.textContent);
    expect(marks).toContain("三大");

    // 清词即恢复折叠驱动渲染。
    setter.call(input, "");
    input.dispatchEvent(new Event("input", { bubbles: true }));
    expect(rowTexts()).toEqual(["全部文件", "1021", "1022"]);
  });

  it("搜索无命中渲染空态行", () => {
    renderChips();
    openMenu();
    const input = document.querySelector<HTMLInputElement>(".resource-group-dropdown-search")!;
    const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!;
    setter.call(input, "不存在");
    input.dispatchEvent(new Event("input", { bubbles: true }));
    expect(screen.getByText("未找到匹配的分组")).toBeTruthy();
    expect(document.querySelectorAll(".resource-group-menu-item").length).toBe(0);
  });

  it("Esc 有词清词（onSelectGroup 不触发），IME 合成中不拦", () => {
    const { onSelectGroup } = renderChips();
    openMenu();
    const input = document.querySelector<HTMLInputElement>(".resource-group-dropdown-search")!;
    const setter = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, "value")!.set!;
    setter.call(input, "1021");
    input.dispatchEvent(new Event("input", { bubbles: true }));
    // 有词 Esc：只清词，不关下拉（useEscapeKey 的关下拉由 stopPropagation 拦下）。
    fireEvent.keyDown(input, { key: "Escape" });
    expect(input.value).toBe("");
    expect(document.querySelector(".resource-group-dropdown")).toBeTruthy();
    expect(onSelectGroup).not.toHaveBeenCalled();
    // IME 合成中的 Esc 不拦（留给输入法撤销候选）。
    setter.call(input, "1021");
    input.dispatchEvent(new Event("input", { bubbles: true }));
    fireEvent.keyDown(input, { key: "Escape", isComposing: true });
    expect(input.value).toBe("1021");
  });
});
