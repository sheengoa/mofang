// @vitest-environment jsdom
// 新建窗口资源模式「已有内容」编辑链路回归：文件承载文本资源（启动归一
// 后 type=file/content=路径）必须出现在下拉里（历史缺陷：按 type 过滤
// 全部滤空），选中后正文经 read_resource_text_detail 回填、名称继承原名
// 主干、分组回填，保存携带 id + resourceName 走编辑更新。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, waitFor } from "@testing-library/react";
import "../i18n";

const invokeMock = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
  if (cmd === "get_setting") return "";
  if (cmd === "get_resource_library_path") return "C:/mock-lib";
  if (cmd === "list_resource_groups") return [];
  if (cmd === "list_clipboard_records") {
    // 搜索参数仅供调用断言（mock 载荷不真正按关键词过滤）。
    void args?.search;
    return [
      {
        id: "rec-prompt-md-1",
        type: "file",
        content: "C:/mock-lib/分镜提示词/登录页分镜.md",
        source_app: "mock",
        created_at: "2026-11-21",
        storage_mode: "resource",
        resource_path: "C:/mock-lib/分镜提示词/登录页分镜.md",
        resource_kind: "text",
        resource_group: "分镜提示词",
        resource_folder: "分镜提示词",
      },
      {
        id: "rec-media-1",
        type: "file",
        content: "C:/mock-lib/mock-clip.mp4",
        source_app: "mock",
        created_at: "2026-11-21",
        storage_mode: "resource",
        resource_path: "C:/mock-lib/mock-clip.mp4",
        resource_kind: "video",
        resource_group: null,
      },
    ];
  }
  if (cmd === "get_stash_record_images") return [];
  if (cmd === "read_resource_text_detail") {
    return { content: "登录页分镜提示词正文：\n开场：地铁站台晨光逆光剪影。", truncated: false };
  }
  if (cmd === "save_stash_record") return { id: "rec-prompt-md-1", storage_mode: "resource", resource_path: "", resource_group: "" };
  return "";
});

// 视频抽帧在 jsdom 无解码器（事件永不回调），打桩立即返回 null——标记
// 缩略保持 mask 图标占位，测试聚焦标记/序列化契约本身。
vi.mock("..domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: vi.fn(async () => null),
  captureVideoPosterFrame: vi.fn(async () => null),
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
    hide: vi.fn(async () => {}),
    scaleFactor: async () => 1,
  }),
}));

vi.mock("@tauri-apps/api/webview", () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: vi.fn(async () => () => {}),
  }),
}));

import ClipboardCreateDialog from "../components/ClipboardCreateDialog";

// jsdom 不实现 innerText（StashEditor 摘要逻辑依赖），用 textContent 等价替身。
Object.defineProperty(HTMLElement.prototype, "innerText", {
  get(this: HTMLElement) {
    return this.textContent ?? "";
  },
  configurable: true,
});

// jsdom 无 requestAnimationFrame：同步执行一帧（编辑器挂载/占位插入的光标落位）。
if (!globalThis.requestAnimationFrame) {
  globalThis.requestAnimationFrame = ((cb: FrameRequestCallback) => {
    cb(0);
    return 0;
  }) as typeof requestAnimationFrame;
}

// 「已有内容」触发器/菜单必须排除分组选择器——分组 picker 复用同一组
// stash-picker 类名（clipboard-create-group-picker 叠加其上），DOM 序靠前。
const findTrigger = (container: HTMLElement) =>
  container.querySelector<HTMLButtonElement>(
    ".clipboard-create-stash-picker:not(.clipboard-create-group-picker) .clipboard-create-chip-trigger",
  );

const findMenu = (container: HTMLElement) =>
  container.querySelector<HTMLElement>(
    ".clipboard-create-stash-picker:not(.clipboard-create-group-picker) .clipboard-create-stash-menu",
  );

describe("ClipboardCreateDialog 已有内容编辑", () => {
  beforeEach(() => {
    invokeMock.mockClear();
  });

  afterEach(cleanup);

  it("资源模式下拉列出文件承载文本资源（媒体文件排除），选中后正文/名称/分组回填", async () => {
    const { container } = render(<ClipboardCreateDialog />);

    // 切到资源模式：列表按 resources 类别加载。
    const resourceSeg = Array.from(container.querySelectorAll<HTMLButtonElement>(".clipboard-create-dest-seg-item"))
      .find((button) => button.textContent === "资源");
    expect(resourceSeg).toBeTruthy();
    fireEvent.click(resourceSeg!);

    await waitFor(() => {
      expect(findTrigger(container)?.disabled).toBe(false);
    });
    fireEvent.click(findTrigger(container)!);

    // 文件承载文本资源按文件名展示（非路径），带分组次行标注；媒体文件不可编辑不出现。
    const menu = await waitFor(() => {
      const node = findMenu(container);
      expect(node).toBeTruthy();
      return node!;
    });
    expect(menu.textContent).toContain("登录页分镜.md");
    expect(menu.textContent).toContain("分镜提示词");
    expect(menu.textContent).not.toContain("mock-clip.mp4");

    fireEvent.click(menu.querySelector<HTMLButtonElement>(".clipboard-create-stash-option")!);

    // 正文回填自文件读取通道（非 DB content 路径串）。编辑器以
    // key={editorVersion} 重挂载——必须在 waitFor 内重查节点，捕获旧
    // 引用会读到卸载前的空节点。
    await waitFor(() => {
      const editor = container.querySelector<HTMLElement>(".clipboard-create-editor")!;
      expect(editor.textContent).toContain("登录页分镜提示词正文");
    });
    // 名称继承原名主干（去扩展名），分组回填完整路径。
    const nameInput = container.querySelector<HTMLInputElement>("#clipboard-create-resource-name-input")!;
    expect(nameInput.value).toBe("登录页分镜");
    expect(container.querySelector(".clipboard-create-group-picker .clipboard-create-chip-content")?.textContent).toBe("分镜提示词");

    // 保存（更新资源）携带 id + resourceName 走编辑更新。
    const saveButton = container.querySelector<HTMLButtonElement>(".dialog-btn.save")!;
    await waitFor(() => expect(saveButton.disabled).toBe(false));
    fireEvent.click(saveButton);
    await waitFor(() => {
      const saveCall = invokeMock.mock.calls.find(([cmd]) => cmd === "save_stash_record");
      expect(saveCall).toBeTruthy();
    });
    const saveArgs = invokeMock.mock.calls.find(([cmd]) => cmd === "save_stash_record")![1];
    expect(saveArgs?.id).toBe("rec-prompt-md-1");
    expect(saveArgs?.resourceName).toBe("登录页分镜");
    expect(String(saveArgs?.content)).toContain("登录页分镜提示词正文");
  });

  it("下拉搜索框防抖透传 search 参数重拉列表", async () => {
    const { container } = render(<ClipboardCreateDialog />);
    const resourceSeg = Array.from(container.querySelectorAll<HTMLButtonElement>(".clipboard-create-dest-seg-item"))
      .find((button) => button.textContent === "资源");
    fireEvent.click(resourceSeg!);
    await waitFor(() => {
      expect(findTrigger(container)?.disabled).toBe(false);
    });
    fireEvent.click(findTrigger(container)!);
    await waitFor(() => {
      expect(findMenu(container)?.querySelector(".clipboard-create-stash-search")).toBeTruthy();
    });

    const searchInput = findMenu(container)!.querySelector<HTMLInputElement>(".clipboard-create-stash-search")!;
    fireEvent.change(searchInput, { target: { value: "登录页" } });

    // 防抖（250ms）结束后按关键词重拉列表（真实定时器，等待透传即可）。
    await waitFor(
      () => {
        const last = invokeMock.mock.calls.filter(([cmd]) => cmd === "list_clipboard_records").at(-1);
        expect(last?.[1]?.search).toBe("登录页");
      },
      { timeout: 1500 },
    );
  });
});
