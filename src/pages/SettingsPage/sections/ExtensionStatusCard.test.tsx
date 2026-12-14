// @vitest-environment jsdom
// 浏览器扩展状态卡（设置 → 采集）：状态三态语义 + 安装引导。回归锚点：
// 此前只要采集服务在跑就显示「已连接」——没装插件的用户看到的也是
// 「已连接」，且卡里没有任何安装入口。插件文件随安装包落地，卡内不提供
// 任何下载入口。invoke/event/剪贴板全 mock，i18n 用真实模块（zh-CN 文案断言）。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../../i18n";

const { invokeMock, eventHandlers, writeText } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  eventHandlers: new Map<string, (payload: unknown) => void>(),
  writeText: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn((event: string, handler: (payload: unknown) => void) => {
    eventHandlers.set(event, handler);
    return Promise.resolve(() => {
      eventHandlers.delete(event);
    });
  }),
}));

import { ExtensionStatusCard } from "./ExtensionStatusCard";

const RUNNING = "http://127.0.0.1:52780";
const DIR = "C:\\Users\\dev\\AppData\\Local\\MoFang\\extension";
const DIR_MISSING = "安装包内未找到浏览器插件目录，请重新安装墨坊";

const info = (extensionSeenAtMs: number | null, running = true) => ({
  running,
  origin: RUNNING,
  port: 52780,
  extensionSeenAtMs,
});

function mockBackend(options: { seenAt?: number | null; running?: boolean; dirError?: boolean } = {}) {
  invokeMock.mockImplementation(async (command: string) => {
    if (command === "get_collect_server_info") return info(options.seenAt ?? null, options.running ?? true);
    if (command === "get_extension_dir") {
      // 真实后端（Tauri invoke）以纯字符串拒绝，不是 Error 实例。
      if (options.dirError) throw DIR_MISSING;
      return DIR;
    }
    if (command === "open_extension_dir") return null;
    return undefined;
  });
}

/** 等「连接状态」那一行落定到指定文案（状态是异步取的）。 */
async function waitForStatus(text: string) {
  await waitFor(() => {
    expect(document.querySelector(".settings-collect-ok")?.textContent).toBe(text);
  });
}

describe("ExtensionStatusCard · 浏览器扩展状态与安装引导", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    eventHandlers.clear();
    writeText.mockReset().mockResolvedValue(undefined);
    Object.defineProperty(navigator, "clipboard", {
      value: { writeText },
      configurable: true,
    });
  });

  afterEach(cleanup);

  it("服务在跑但插件从未连过：显示「未检测到插件」而非「已连接」，引导默认展开", async () => {
    mockBackend({ seenAt: null });
    render(<ExtensionStatusCard />);

    // 回归锚点：旧实现在这个状态下显示「已连接 · …」。
    await waitForStatus("未检测到插件");
    expect(screen.queryByText(`已连接 · ${RUNNING}`)).toBeNull();

    expect(screen.getByText("把网页里的视频、图片直接存进资源库。三步装好浏览器插件：")).toBeTruthy();
    expect(screen.getByText("打开右上角的「开发者模式」")).toBeTruthy();
    expect(screen.getByText("点「加载已解压的扩展」，选择下面这个插件目录")).toBeTruthy();
    // 引导展开才取目录；取到后原样展示（用户要在文件选择框里粘这个路径）。
    await waitFor(() => {
      expect(screen.getByText(DIR)).toBeTruthy();
    });
    expect(invokeMock.mock.calls.some(([command]) => command === "get_extension_dir")).toBe(true);
  });

  it("扩展管理页地址明文可见（复制失败也有出路），复制按钮写入剪贴板并短暂显示「已复制」", async () => {
    mockBackend({ seenAt: null });
    render(<ExtensionStatusCard />);
    await waitForStatus("未检测到插件");

    // 地址是文本而不是只藏在悬停提示里：实测嵌入式浏览器里剪贴板写入会静默失败。
    expect(screen.getByText("chrome://extensions")).toBeTruthy();
    expect(screen.getByText("edge://extensions")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Chrome" }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith("chrome://extensions");
    });
    expect(await screen.findByRole("button", { name: "已复制" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Edge" }));
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith("edge://extensions");
    });
  });

  it("复制插件目录路径；打开插件目录走命令", async () => {
    mockBackend({ seenAt: null });
    render(<ExtensionStatusCard />);
    await waitForStatus("未检测到插件");

    const openButton = await screen.findByRole("button", { name: "打开插件目录" });
    expect((openButton as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "复制" }));
    await waitFor(() => {
      expect(writeText).toHaveBeenLastCalledWith(DIR);
    });
    fireEvent.click(openButton);
    await waitFor(() => {
      expect(invokeMock.mock.calls.some(([command]) => command === "open_extension_dir")).toBe(true);
    });
  });

  it("引导里没有任何下载入口：全程只调采集状态、插件目录两类命令", async () => {
    mockBackend({ seenAt: null, dirError: true });
    render(<ExtensionStatusCard />);
    await waitForStatus("未检测到插件");
    expect(await screen.findByRole("alert")).toBeTruthy();

    expect(screen.queryByRole("button", { name: /下载/ })).toBeNull();
    expect(screen.queryByRole("link")).toBeNull();
    const commands = new Set(invokeMock.mock.calls.map(([command]) => command));
    expect([...commands].sort()).toEqual(["get_collect_server_info", "get_extension_dir"]);
  });

  it("插件连过：显示「已连接」，引导默认收起，点「展开」才出现三步", async () => {
    mockBackend({ seenAt: Date.now() - 60_000 });
    render(<ExtensionStatusCard />);

    await waitForStatus(`已连接 · ${RUNNING}`);
    expect(screen.queryByText("打开右上角的「开发者模式」")).toBeNull();
    // 收起状态下不解析目录。
    expect(invokeMock.mock.calls.some(([command]) => command === "get_extension_dir")).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "展开" }));
    expect(screen.getByText("打开右上角的「开发者模式」")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "收起" }));
    expect(screen.queryByText("打开右上角的「开发者模式」")).toBeNull();
  });

  it("引导开着时插件装好（collect-extension-seen）：状态当场翻成「已连接」并自动收起", async () => {
    let seenAt: number | null = null;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_collect_server_info") return info(seenAt);
      if (command === "get_extension_dir") return DIR;
      return undefined;
    });
    render(<ExtensionStatusCard />);
    await waitForStatus("未检测到插件");
    expect(screen.getByText("打开右上角的「开发者模式」")).toBeTruthy();

    // 模拟 Rust 侧首次检测到扩展：先落时间戳，再 emit。
    seenAt = Date.now();
    const handler = eventHandlers.get("collect-extension-seen");
    expect(handler).toBeTruthy();
    await act(async () => {
      handler?.({});
    });

    await waitForStatus(`已连接 · ${RUNNING}`);
    expect(screen.queryByText("打开右上角的「开发者模式」")).toBeNull();
  });

  it("服务未运行：显示未运行原因，引导不默认展开", async () => {
    mockBackend({ seenAt: null, running: false });
    render(<ExtensionStatusCard />);

    await waitForStatus("未运行（端口被占用或服务未启动）");
    expect(screen.queryByText("打开右上角的「开发者模式」")).toBeNull();
  });

  it("随包目录不可用：显示「请重新安装」，打开目录置灰，复制地址仍可用", async () => {
    mockBackend({ seenAt: null, dirError: true });
    render(<ExtensionStatusCard />);
    await waitForStatus("未检测到插件");

    expect((await screen.findByRole("alert")).textContent).toBe(DIR_MISSING);
    expect(screen.getByText("插件目录不可用")).toBeTruthy();
    expect((screen.getByRole("button", { name: "打开插件目录" }) as HTMLButtonElement).disabled).toBe(true);
    // 复制浏览器地址不依赖目录，仍可用。
    expect((screen.getByRole("button", { name: "Chrome" }) as HTMLButtonElement).disabled).toBe(false);
  });
});
