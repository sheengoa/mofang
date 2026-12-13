// @vitest-environment jsdom
// 关于页组件回归：版本与外链行渲染、检查更新三态（无更新/有更新→下载→
// 就绪→重启）、Star 横幅关闭持久化。updater/process/event 全 mock，
// store 用真实现（同 settingsStore.test 的 tauri mock 组合）。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../../i18n";

const { invokeMock, checkMock, relaunchMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  checkMock: vi.fn(),
  relaunchMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
  emit: vi.fn(async () => {}),
}));

vi.mock("@tauri-apps/plugin-updater", () => ({
  check: checkMock,
}));

vi.mock("@tauri-apps/plugin-process", () => ({
  relaunch: relaunchMock,
}));

import { AboutSection } from "./AboutSection";
import { useSettingsStore } from "../../../stores/settingsStore";
import { APP_VERSION } from "../../../domain/appInfo";

function fakeUpdate(version: string) {
  return {
    version,
    body: "release notes",
    downloadAndInstall: vi.fn((onEvent: (event: unknown) => void) => {
      onEvent({ event: "Started", data: { contentLength: 100 } });
      onEvent({ event: "Progress", data: { chunkLength: 100 } });
      onEvent({ event: "Finished" });
      return Promise.resolve();
    }),
  };
}

describe("AboutSection", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    checkMock.mockReset();
    relaunchMock.mockReset();
    useSettingsStore.setState({ autoUpdateEnabled: false, starBannerDismissed: false });
  });

  afterEach(cleanup);

  it("渲染版本号、自动下载开关、外链行与 Star 横幅", () => {
    render(<AboutSection />);

    expect(screen.getByText(`版本 v${APP_VERSION}`)).toBeTruthy();
    expect(screen.getByText("自动下载更新")).toBeTruthy();
    expect(screen.getByRole("button", { name: "官方网站" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "更新日志" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "GitHub 仓库" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "开源许可" })).toBeTruthy();
    expect(screen.getByText("如果墨坊帮到了你，请在 GitHub 点个 Star，这对我们意义重大")).toBeTruthy();
    // 初始无状态行（未检查过）
    expect(screen.queryByText("已是最新版本")).toBeNull();
  });

  it("检查更新无新版本：显示已是最新", async () => {
    checkMock.mockResolvedValue(null);
    render(<AboutSection />);

    fireEvent.click(screen.getByRole("button", { name: "检查更新" }));

    await waitFor(() => {
      expect(screen.getByText("已是最新版本")).toBeTruthy();
    });
  });

  it("有更新→下载安装→就绪→立即重启触发 relaunch", async () => {
    checkMock.mockResolvedValue(fakeUpdate("9.9.9"));
    render(<AboutSection />);

    fireEvent.click(screen.getByRole("button", { name: "检查更新" }));

    await waitFor(() => {
      expect(screen.getByText("发现新版本 v9.9.9")).toBeTruthy();
    });

    fireEvent.click(screen.getByRole("button", { name: "下载并安装" }));

    await waitFor(() => {
      expect(screen.getByText("更新已就绪，重启应用生效")).toBeTruthy();
    });

    fireEvent.click(screen.getByRole("button", { name: "立即重启" }));
    expect(relaunchMock).toHaveBeenCalledTimes(1);
  });

  it("检查失败：行内报错并可重试", async () => {
    checkMock.mockRejectedValue(new Error("endpoint unreachable"));
    vi.spyOn(console, "error").mockImplementation(() => {});
    render(<AboutSection />);

    fireEvent.click(screen.getByRole("button", { name: "检查更新" }));

    // 正文为本地化文案，插件原始报错降级为悬停提示（title），不再直接上屏
    await waitFor(() => {
      expect(screen.getByText("检查更新失败，请检查网络后重试")).toBeTruthy();
    });
    expect(screen.getByTitle(/endpoint unreachable/)).toBeTruthy();

    checkMock.mockResolvedValue(null);
    fireEvent.click(screen.getByRole("button", { name: "重试" }));
    await waitFor(() => {
      expect(screen.getByText("已是最新版本")).toBeTruthy();
    });
  });

  it("Star 横幅 × 关闭：持久化并消失", async () => {
    render(<AboutSection />);

    fireEvent.click(screen.getByRole("button", { name: "关闭" }));

    await waitFor(() => {
      expect(invokeMock).toHaveBeenCalledWith("set_setting", {
        key: "star_banner_dismissed",
        value: "1",
      });
    });
    expect(screen.queryByText(/请在 GitHub 点个 Star/)).toBeNull();
  });
});
