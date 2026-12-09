// @vitest-environment jsdom
// 守护测试：剪切板页对 store loadError 的可见呈现。store 早已在加载失败
// 时写入 loadError（clipboardStore loadRecords 的 catch），但页面此前零
// 消费——列表失败时只剩「暂无记录」的空态假象。对齐资源页：失败条 +
// 重试入口，点击重试按当前视图重新发起加载。挂载完整页面（同
// resourceMissingCleanup.test.tsx 的整页挂载范式），任何渲染抛错即红。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";

afterEach(cleanup);

const invokeMock = vi.fn(async (cmd: string) => {
  switch (cmd) {
    case "list_clipboard_records":
      // 列表加载失败：store 的 catch 落 loadError，页面必须呈现出来。
      throw new Error("list failed: db down");
    case "list_all_settings":
      return {};
    case "list_scheduled_pastes":
      return [];
    default:
      return null;
  }
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string) => invokeMock(cmd),
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
}));

import "../i18n";
import ClipboardPage from "../pages/ClipboardPage";
import { useClipboardStore } from "../stores/clipboardStore";

// jsdom 没有 IntersectionObserver / ResizeObserver（卡片懒加载与瀑布流
// 列数计算用到）；真实 WebView 存在。
class ObserverStub {
  observe() {}
  unobserve() {}
  disconnect() {}
}
vi.stubGlobal("IntersectionObserver", ObserverStub);
vi.stubGlobal("ResizeObserver", ObserverStub);

beforeEach(() => {
  // 视图状态整组复位：store 是模块级单例，上一用例的失败态不得泄漏。
  useClipboardStore.setState({
    records: [],
    search: "",
    loading: false,
    loadError: null,
    loadedOnce: false,
    hasMore: true,
    category: "all",
    initialized: false,
    resourceGroup: null,
    resourceTag: null,
  });
});

describe("ClipboardPage loadError 呈现", () => {
  it("列表加载失败时渲染失败条与重试入口（不再只剩空态假象）", async () => {
    render(<ClipboardPage />);
    await waitFor(() => {
      expect(screen.getByText("剪切板记录加载失败")).toBeTruthy();
    });
    expect(screen.getByRole("alert")).toBeTruthy();
    expect(screen.getByText("重试")).toBeTruthy();
  });

  it("点击重试按当前视图重新发起加载", async () => {
    render(<ClipboardPage />);
    await waitFor(() => {
      expect(screen.getByText("重试")).toBeTruthy();
    });
    const loadCalls = () =>
      invokeMock.mock.calls.filter(([cmd]) => cmd === "list_clipboard_records").length;
    const before = loadCalls();

    fireEvent.click(screen.getByText("重试"));
    await waitFor(() => {
      expect(loadCalls()).toBeGreaterThan(before);
    });
  });
});
