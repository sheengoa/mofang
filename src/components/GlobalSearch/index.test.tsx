// @vitest-environment jsdom
// 守护测试：全局搜索（Ctrl+K 命令面板）。钉组件层接线：Ctrl+K 开关与
// dialog-overlay 在途守卫、防抖透传（search 参数进后端命令）、三域分组
// 渲染、Enter 直开首条（经 pendingOpen 交接 + 面板切换）、Esc 两段式
// （有关键词清词不关面板 / 无关键词关面板）、IME 合成中的 Enter 不触发、
// ArrowUp/Down 选区移动。
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import "../../i18n";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn().mockResolvedValue(() => {}),
  emit: vi.fn().mockResolvedValue(undefined),
}));

import GlobalSearch from "./index";
import {
  useGlobalSearchStore,
  filterPhrases,
} from "../../stores/globalSearchStore";
import type { ClipboardRecord, Phrase } from "../../types";

const clipRecord: ClipboardRecord = {
  id: "clip-gs-1",
  type: "text",
  content: "反差开场白 命中词",
  source_app: "",
  created_at: "2026-01-01T00:00:00Z",
};

const resourceRecord: ClipboardRecord = {
  id: "res-gs-1",
  type: "file",
  content: "scripts/a.txt",
  source_app: "",
  created_at: "2026-01-01T00:00:00Z",
  resource_path: "/lib/scripts/a.txt",
  resource_kind: "text",
};

const phrase: Phrase = {
  id: "ph-gs-1",
  group_id: "g1",
  title: "开场钩子",
  content: "正文里也有命中词",
  input_type: "text",
  source_path: "",
  file_size: 0,
  sort_order: 0,
  created_at: "2026-01-01T00:00:00Z",
  updated_at: "2026-01-01T00:00:00Z",
};

beforeEach(() => {
  invokeMock.mockReset();
  invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === "list_clipboard_records") {
      if (args?.category === "resources") return [resourceRecord];
      return [clipRecord];
    }
    if (cmd === "list_all_phrases") return [phrase];
    return null;
  });
  useGlobalSearchStore.setState({ pendingOpen: null, phrases: null });
});

afterEach(() => {
  // 本环境无 RTL 自动清理（vitest 非 globals 模式）：显式 unmount——
  // GlobalSearch 挂 window 级 keydown 监听，DOM 内层hard清不掉监听器，
  // 残留会让下一例的 Ctrl+K 被旧实例再开关一次。
  cleanup();
  document.body.innerHTML = "";
  vi.restoreAllMocks();
  useGlobalSearchStore.setState({ pendingOpen: null, phrases: null });
});

function renderPanel() {
  const onNavigate = vi.fn();
  render(<GlobalSearch onNavigate={onNavigate} />);
  return { onNavigate };
}

const openPanel = () => {
  fireEvent.keyDown(window, { key: "k", ctrlKey: true });
};

describe("GlobalSearch", () => {
  it("Ctrl+K 打开面板，再按一次关闭", () => {
    const { onNavigate } = renderPanel();
    openPanel();
    expect(screen.getByRole("dialog")).not.toBeNull();
    openPanel();
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(onNavigate).not.toHaveBeenCalled();
  });

  it("dialog-overlay 在途（确认框/管理弹窗）时 Ctrl+K 不抢焦点", () => {
    renderPanel();
    const backdrop = document.createElement("div");
    backdrop.className = "dialog-overlay";
    document.body.appendChild(backdrop);
    openPanel();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("输入防抖 300ms 后 search 参数透传后端，三域分组渲染", async () => {
    renderPanel();
    openPanel();
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "命中词" } });
    await vi.waitFor(() => {
      expect(
        invokeMock,
      ).toHaveBeenCalledWith(
        "list_clipboard_records",
        expect.objectContaining({ search: "命中词" }),
      );
    });
    await vi.waitFor(() => {
      // 剪藏 + 资源 + 快捷输入三组各一条（空组隐藏）。
      expect(screen.getAllByTestId("global-search-row").length).toBe(3);
    });
    // 分组标题各出现一次（行尾徽章同名文本不在断言范围）。
    expect(screen.getByText("剪切板", { selector: ".global-search-section-title" })).not.toBeNull();
    expect(screen.getByText("快捷输入", { selector: ".global-search-section-title" })).not.toBeNull();
    expect(screen.getByText("资源", { selector: ".global-search-section-title" })).not.toBeNull();
  });

  it("Enter 直开首条：切换面板 + pendingOpen 交接记录本体", async () => {
    const { onNavigate } = renderPanel();
    openPanel();
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "命中词" } });
    await vi.waitFor(() => {
      expect(screen.getAllByTestId("global-search-row").length).toBe(3);
    });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    expect(onNavigate).toHaveBeenCalledWith("clipboard");
    expect(useGlobalSearchStore.getState().pendingOpen).toMatchObject({
      panel: "clipboard",
      record: { id: clipRecord.id },
    });
    // 打开后面板收起。
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("ArrowDown 移动选区后 Enter 直开第二行（快捷输入域，交接 phrase）", async () => {
    const { onNavigate } = renderPanel();
    openPanel();
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "命中词" } });
    await vi.waitFor(() => {
      expect(screen.getAllByTestId("global-search-row").length).toBe(3);
    });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "ArrowDown" });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    expect(onNavigate).toHaveBeenCalledWith("phrases");
    expect(useGlobalSearchStore.getState().pendingOpen).toMatchObject({
      panel: "phrases",
      phrase: { id: phrase.id },
    });
  });

  it("Esc 两段式：有关键词清词不关面板，无关键词关面板", async () => {
    renderPanel();
    openPanel();
    const input = screen.getByRole("textbox");
    fireEvent.change(input, { target: { value: "命中词" } });
    fireEvent.keyDown(input, { key: "Escape" });
    expect((input as HTMLInputElement).value).toBe("");
    expect(screen.queryByRole("dialog")).not.toBeNull();
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("IME 合成中的 Enter 属输入法确认候选：不触发直开", async () => {
    const { onNavigate } = renderPanel();
    openPanel();
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "命中词" } });
    await vi.waitFor(() => {
      expect(screen.getAllByTestId("global-search-row").length).toBe(3);
    });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter", isComposing: true });
    expect(onNavigate).not.toHaveBeenCalled();
    expect(useGlobalSearchStore.getState().pendingOpen).toBeNull();
  });

  it("filterPhrases 按 content+title 小写 includes 过滤（同 PhrasePage 口径）", () => {
    expect(filterPhrases([phrase], "钩子").map((p) => p.id)).toEqual([phrase.id]);
    expect(filterPhrases([phrase], "命中词").map((p) => p.id)).toEqual([phrase.id]);
    expect(filterPhrases([phrase], "HIT-MISS")).toEqual([]);
    expect(filterPhrases(null, "钩子")).toEqual([]);
    expect(filterPhrases([phrase], "  ")).toEqual([]);
  });
});
