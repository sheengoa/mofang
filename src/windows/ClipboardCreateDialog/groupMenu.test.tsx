// @vitest-environment jsdom
// 新建窗口分组下拉三件套回归：默认全折叠（上下文唤起播种）、本地搜索
// 命中自动展开祖先链并高亮、footer 新建顶层分组、行尾 + 新建子分组、
// 重名错误内联呈现、Esc 链（表单 → 菜单 → 隐窗）逐层消化。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, waitFor } from "@testing-library/react";
import "../../i18n";
import type { ResourceFolder } from "../../types";

const { invokeMock, hideSpy, dragDropHandler } = vi.hoisted(() => ({
  invokeMock: vi.fn<(cmd: string, args?: Record<string, unknown>) => Promise<unknown>>(),
  hideSpy: vi.fn<() => Promise<void>>(),
  dragDropHandler: {
    current: null as ((event: { payload: { type: string; paths?: string[] } }) => void) | null,
  },
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

vi.mock("@tauri-apps/api/window", () => ({
  getCurrentWindow: () => ({
    isMaximized: async () => false,
    onResized: vi.fn(async () => () => {}),
    onCloseRequested: vi.fn(async () => () => {}),
    minimize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => {}),
    startResizeDragging: vi.fn(async () => {}),
    hide: hideSpy,
    scaleFactor: async () => 1,
  }),
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: vi.fn(async (
      handler: (event: { payload: { type: string; paths?: string[] } }) => void,
    ) => {
      dragDropHandler.current = handler;
      return () => {};
    }),
  }),
}));

vi.mock("../../domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: vi.fn(async () => null),
  captureVideoPosterFrame: vi.fn(async () => null),
}));

import ClipboardCreateDialog from "./index";

// jsdom 不实现 innerText（StashEditor 摘要逻辑依赖），用 textContent 等价替身。
Object.defineProperty(HTMLElement.prototype, "innerText", {
  get(this: HTMLElement) {
    return this.textContent ?? "";
  },
  configurable: true,
});

// jsdom 无 requestAnimationFrame：同步执行一帧。
if (!globalThis.requestAnimationFrame) {
  globalThis.requestAnimationFrame = ((cb: FrameRequestCallback) => {
    cb(0);
    return 0;
  }) as typeof requestAnimationFrame;
}

// 分组树 mock（可变）：未分组固定首位 + 两层真实分组。create_resource_group
// 与后端同语义——重名报错、插入后重拉可见。
let groupsTree: ResourceFolder[] = [];

function resetGroupsTree() {
  groupsTree = [
    { name: "", path: "", count: 3, children: [] },
    {
      name: "分镜提示词",
      path: "分镜提示词",
      count: 2,
      children: [{ name: "分镜提示词/场景", path: "分镜提示词/场景", count: 1, children: [] }],
    },
    { name: "人物抠图", path: "人物抠图", count: 5, children: [] },
  ];
}

function findGroupPath(path: string): boolean {
  const walk = (level: ResourceFolder[]): boolean => (
    level.some((folder) => folder.path === path || walk(folder.children ?? []))
  );
  return walk(groupsTree);
}

function insertGroup(path: string): void {
  const parts = path.split("/");
  let level = groupsTree;
  let prefix = "";
  for (const [index, part] of parts.entries()) {
    prefix = prefix ? `${prefix}/${part}` : part;
    let node = level.find((folder) => folder.path === prefix);
    if (!node) {
      node = { name: part, path: prefix, count: 0, children: [] };
      level.push(node);
    }
    if (index === parts.length - 1) return;
    level = node.children;
  }
}

invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
  if (cmd === "get_setting") return "";
  if (cmd === "list_resource_groups") return groupsTree;
  if (cmd === "create_resource_group") {
    const path = String(args?.name ?? "").replace(/[\\/]+/g, "/").replace(/^\/|\/$/g, "");
    if (!path) throw new Error("分组名称不能为空");
    if (findGroupPath(path)) throw new Error("分组已存在");
    insertGroup(path);
    return { name: path, count: 0 };
  }
  if (cmd === "list_clipboard_records") return [];
  return "";
});

const findGroupTrigger = (container: HTMLElement) =>
  container.querySelector<HTMLButtonElement>(".clipboard-create-group-picker .clipboard-create-chip-trigger");

const findGroupMenu = (container: HTMLElement) =>
  container.querySelector<HTMLElement>(".clipboard-create-group-picker .clipboard-create-group-menu");

// 切到资源模式并展开分组菜单（挂载期已播种默认全折叠）。
async function openGroupMenu() {
  const utils = render(<ClipboardCreateDialog />);
  const { container } = utils;
  const resourceSeg = Array.from(container.querySelectorAll<HTMLButtonElement>(".clipboard-create-dest-seg-item"))
    .find((button) => button.textContent === "资源");
  expect(resourceSeg).toBeTruthy();
  fireEvent.click(resourceSeg!);
  await waitFor(() => expect(findGroupTrigger(container)).toBeTruthy());
  fireEvent.click(findGroupTrigger(container)!);
  const menu = await waitFor(() => {
    const node = findGroupMenu(container);
    expect(node).toBeTruthy();
    return node!;
  });
  return { container, menu };
}

describe("ClipboardCreateDialog 分组下拉", () => {
  beforeEach(() => {
    invokeMock.mockClear();
    hideSpy.mockClear();
    resetGroupsTree();
  });

  afterEach(cleanup);

  it("默认全折叠：只见顶层行，展开后菜单重开保留展开记忆", async () => {
    const { container, menu } = await openGroupMenu();
    expect(menu.textContent).toContain("分镜提示词");
    expect(menu.textContent).toContain("人物抠图");
    // 子级行默认折叠不可见（顶层折叠集合由挂载期播种）。
    expect(menu.textContent).not.toContain("场景");

    // 展开有子级的顶层分组（无子级行的 twist 按钮禁用）。
    const enabledTwists = Array.from(menu.querySelectorAll<HTMLButtonElement>(".resource-group-twist"))
      .filter((button) => !button.disabled);
    expect(enabledTwists.length).toBe(1);
    fireEvent.click(enabledTwists[0]);
    await waitFor(() => expect(menu.textContent).toContain("场景"));

    // 收起再重开（菜单展开触发的增量刷新不重置展开记忆）。
    fireEvent.click(findGroupTrigger(container)!);
    await waitFor(() => expect(findGroupMenu(container)).toBeNull());
    fireEvent.click(findGroupTrigger(container)!);
    const reopened = await waitFor(() => {
      const node = findGroupMenu(container);
      expect(node).toBeTruthy();
      return node!;
    });
    expect(reopened.textContent).toContain("场景");
  });

  it("搜索命中子分组：祖先链自动展开并高亮，清词恢复折叠", async () => {
    const { menu } = await openGroupMenu();
    const searchInput = menu.querySelector<HTMLInputElement>(".clipboard-create-stash-search")!;
    expect(searchInput).toBeTruthy();

    fireEvent.change(searchInput, { target: { value: "场景" } });

    // 命中行出现且带高亮标记，祖先链（分镜提示词）保留以维持树形。
    await waitFor(() => {
      const marks = Array.from(menu.querySelectorAll("mark"));
      expect(marks.length).toBeGreaterThan(0);
      expect(marks.some((mark) => mark.textContent === "场景")).toBe(true);
    });
    expect(menu.textContent).toContain("分镜提示词");

    // 清词即恢复折叠驱动渲染：命中行消失，祖先的折叠记忆不受搜索污染。
    fireEvent.change(searchInput, { target: { value: "" } });
    await waitFor(() => expect(menu.textContent).not.toContain("场景"));
    expect(menu.textContent).toContain("分镜提示词");
  });

  it("footer 新建顶层分组：创建即成为保存目标，重拉后树中可见", async () => {
    const { container, menu } = await openGroupMenu();
    fireEvent.click(menu.querySelector<HTMLButtonElement>(".clipboard-create-group-footer-new")!);

    const formInput = await waitFor(() => {
      const node = menu.querySelector<HTMLInputElement>(".clipboard-create-group-form-input");
      expect(node).toBeTruthy();
      return node!;
    });
    expect(menu.textContent).toContain("将创建到：顶层");

    fireEvent.change(formInput, { target: { value: "新素材" } });
    fireEvent.click(menu.querySelector<HTMLButtonElement>(".clipboard-create-group-form-actions .dialog-btn.save")!);

    await waitFor(() => {
      const call = invokeMock.mock.calls.find(
        ([cmd, args]) => cmd === "create_resource_group" && args?.name === "新素材",
      );
      expect(call).toBeTruthy();
    });
    // 新组直接成为保存目标（chip 文案刷新）。
    await waitFor(() => {
      expect(container.querySelector(".clipboard-create-group-picker .clipboard-create-chip-content")?.textContent)
        .toBe("新素材");
    });
    // 表单收起回到新建入口，新组行出现且选中。
    await waitFor(() => expect(menu.querySelector(".clipboard-create-group-form-input")).toBeNull());
    expect(menu.querySelector(".clipboard-create-group-footer-new")).toBeTruthy();
    await waitFor(() => {
      const selected = Array.from(menu.querySelectorAll<HTMLButtonElement>(".clipboard-create-stash-option"))
        .find((button) => button.classList.contains("selected"));
      expect(selected?.textContent).toContain("新素材");
    });
  });

  it("行尾 + 新建子分组：Enter 提交父/子拼接路径，祖先链自动展开", async () => {
    const { container, menu } = await openGroupMenu();
    const entry = Array.from(menu.querySelectorAll<HTMLElement>(".resource-group-menu-entry")).find(
      // 行文案 = 标签 + 计数（"分镜提示词2"），按 content span 精确匹配标签。
      (element) => element.querySelector(".clipboard-create-stash-option-content")?.textContent === "分镜提示词",
    );
    expect(entry).toBeTruthy();
    fireEvent.click(entry!.querySelector<HTMLButtonElement>(".clipboard-create-group-add")!);

    const formInput = await waitFor(() => {
      const node = menu.querySelector<HTMLInputElement>(".clipboard-create-group-form-input");
      expect(node).toBeTruthy();
      return node!;
    });
    expect(menu.textContent).toContain("将创建到：分镜提示词");

    fireEvent.change(formInput, { target: { value: "跑酷" } });
    fireEvent.keyDown(formInput, { key: "Enter" });

    await waitFor(() => {
      const call = invokeMock.mock.calls.find(
        ([cmd, args]) => cmd === "create_resource_group" && args?.name === "分镜提示词/跑酷",
      );
      expect(call).toBeTruthy();
    });
    // chip 展示完整路径；父分组折叠被展开，新子组行直接可见。
    await waitFor(() => {
      expect(container.querySelector(".clipboard-create-group-picker .clipboard-create-chip-content")?.textContent)
        .toBe("分镜提示词 / 跑酷");
    });
    await waitFor(() => expect(menu.textContent).toContain("跑酷"));
  });

  it("重名创建失败：后端错误内联呈现，表单不关可改名重试", async () => {
    const { menu } = await openGroupMenu();
    fireEvent.click(menu.querySelector<HTMLButtonElement>(".clipboard-create-group-footer-new")!);
    const formInput = await waitFor(() => {
      const node = menu.querySelector<HTMLInputElement>(".clipboard-create-group-form-input");
      expect(node).toBeTruthy();
      return node!;
    });
    fireEvent.change(formInput, { target: { value: "人物抠图" } });
    fireEvent.click(menu.querySelector<HTMLButtonElement>(".clipboard-create-group-form-actions .dialog-btn.save")!);

    await waitFor(() => {
      expect(menu.querySelector(".clipboard-create-group-form-error")?.textContent).toContain("分组已存在");
    });
    // 表单仍开着，输入未清，用户可直接改名重试。
    expect(menu.querySelector(".clipboard-create-group-form-input")).toBeTruthy();
    expect(menu.querySelector<HTMLInputElement>(".clipboard-create-group-form-input")!.value).toBe("人物抠图");
    expect(findGroupPath("人物抠图")).toBe(true);
  });

  it("Esc 链逐层消化：表单开着先只关表单，再关菜单，最后才隐窗", async () => {
    const { container, menu } = await openGroupMenu();
    fireEvent.click(menu.querySelector<HTMLButtonElement>(".clipboard-create-group-footer-new")!);
    await waitFor(() => expect(menu.querySelector(".clipboard-create-group-form-input")).toBeTruthy());

    const dialogRoot = container.querySelector<HTMLElement>(".clipboard-create-dialog")!;
    // 第一次 Esc：只关表单，菜单保持，窗口不隐。
    fireEvent.keyDown(dialogRoot, { key: "Escape" });
    await waitFor(() => expect(menu.querySelector(".clipboard-create-group-form-input")).toBeNull());
    expect(findGroupMenu(container)).toBeTruthy();
    expect(hideSpy).not.toHaveBeenCalled();

    // 第二次 Esc：关菜单。
    fireEvent.keyDown(dialogRoot, { key: "Escape" });
    await waitFor(() => expect(findGroupMenu(container)).toBeNull());
    expect(hideSpy).not.toHaveBeenCalled();

    // 第三次 Esc：隐窗。
    fireEvent.keyDown(dialogRoot, { key: "Escape" });
    await waitFor(() => expect(hideSpy).toHaveBeenCalled());
  });

  it("选择分组后「已有内容」列表按分组过滤，未分组=全库", async () => {
    const { container, menu } = await openGroupMenu();
    // 选顶层分组人物抠图：列表重拉携带 resourceGroup（子树语义由后端）。
    const targetOption = Array.from(menu.querySelectorAll<HTMLButtonElement>(
      ".clipboard-create-stash-option",
    )).find((button) => button.querySelector(".clipboard-create-stash-option-content")?.textContent === "人物抠图");
    expect(targetOption).toBeTruthy();
    fireEvent.click(targetOption!);
    await waitFor(() => {
      const last = invokeMock.mock.calls.filter(([cmd]) => cmd === "list_clipboard_records").at(-1);
      expect(last?.[1]?.resourceGroup).toBe("人物抠图");
    });
    // 选回未分组（空路径）：不传 resourceGroup = 全库。
    fireEvent.click(findGroupTrigger(container)!);
    const reopenedMenu = await waitFor(() => {
      const node = findGroupMenu(container);
      expect(node).toBeTruthy();
      return node!;
    });
    const ungroupedOption = Array.from(reopenedMenu.querySelectorAll<HTMLButtonElement>(".clipboard-create-stash-option"))
      .find((button) => button.querySelector(".clipboard-create-stash-option-content")?.textContent === "未分组");
    expect(ungroupedOption).toBeTruthy();
    fireEvent.click(ungroupedOption!);
    await waitFor(() => {
      const last = invokeMock.mock.calls.filter(([cmd]) => cmd === "list_clipboard_records").at(-1);
      expect(last?.[1]?.resourceGroup).toBeUndefined();
    });
  });

  it("资源模式拖入文件且正文无实文时名称预填文件主干，已有名称不覆盖", async () => {
    const { container } = render(<ClipboardCreateDialog />);
    const resourceSeg = Array.from(container.querySelectorAll<HTMLButtonElement>(".clipboard-create-dest-seg-item"))
      .find((button) => button.textContent === "资源");
    expect(resourceSeg).toBeTruthy();
    fireEvent.click(resourceSeg!);

    // 模拟文件管理器拖放：一文件一视频（视频走 videos 镜像，文件优先预填）。
    await waitFor(() => expect(dragDropHandler.current).toBeTruthy());
    dragDropHandler.current!({ payload: { type: "drop", paths: ["C:/mock-lib/分镜脚本.txt", "C:/mock-lib/开场.mp4"] } });

    const nameInput = () => container.querySelector<HTMLInputElement>("#clipboard-create-resource-name-input")!;
    await waitFor(() => expect(nameInput().value).toBe("分镜脚本"));
    // 正文出现 [File #1]/[Video #1] 标记（纯附件形态，可逐个删除的导入清单）。
    await waitFor(() => {
      const editor = container.querySelector<HTMLElement>(".clipboard-create-editor")!;
      expect(editor.textContent).toContain("[File #1]");
      expect(editor.textContent).toContain("[Video #1]");
    });

    // 用户已改名称后再次拖入：预填不覆盖用户输入。
    fireEvent.change(nameInput(), { target: { value: "自定义名" } });
    dragDropHandler.current!({ payload: { type: "drop", paths: ["C:/mock-lib/另一文件.md"] } });
    await waitFor(() => {
      const editor = container.querySelector<HTMLElement>(".clipboard-create-editor")!;
      expect(editor.textContent).toContain("[File #2]");
    });
    expect(nameInput().value).toBe("自定义名");
  });
});
