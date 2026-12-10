// @vitest-environment jsdom
// 截图与贴图卡（设置 → 采集）：自持久化卡语义——读取缺省、动作/分组/
// 不透明度即时落库、快捷键注册成功才写设置、注册失败回滚显示。invoke
// 全 mock，i18n 用真实模块（zh-CN 文案断言）。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../i18n";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

import { ScreenshotSettingsCard } from "./ScreenshotSettingsCard";

const SETTINGS_BASE: Record<string, string> = {
  shortcut_screenshot: "Ctrl+Shift+A",
  screenshot_default_action: "save",
  screenshot_default_group: "",
  screenshot_pin_opacity: "80",
};

const GROUPS = [
  { name: "素材", path: "素材", count: 2, children: [{ name: "视频", path: "素材/视频", count: 1, children: [] }] },
  { name: "参考", path: "参考", count: 0, children: [] },
];

/** 点击分段控件里指定文案的选项。 */
function segButton(label: string): HTMLElement {
  return screen.getByRole("radio", { name: label });
}

describe("ScreenshotSettingsCard · 自持久化", () => {
  beforeEach(() => {
    invokeMock.mockReset();
  });

  afterEach(cleanup);

  it("读取设置表并渲染缺省值（快捷键/动作/不透明度/分组树）", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "list_all_settings") return { ...SETTINGS_BASE };
      if (command === "list_resource_groups") return GROUPS;
      return undefined;
    });
    render(<ScreenshotSettingsCard />);

    await waitFor(() => {
      expect(screen.getByText("Ctrl+Shift+A")).toBeTruthy();
    });
    expect(segButton("入库").getAttribute("aria-checked")).toBe("true");
    expect(segButton("复制").getAttribute("aria-checked")).toBe("false");
    const slider = screen.getByRole("slider") as HTMLInputElement;
    expect(slider.value).toBe("80");
  });

  it("切换默认动作与不透明度即时 set_setting", async () => {
    const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
    invokeMock.mockImplementation(async (command: string, args: Record<string, unknown>) => {
      calls.push({ command, args });
      if (command === "list_all_settings") return { ...SETTINGS_BASE };
      if (command === "list_resource_groups") return GROUPS;
      return undefined;
    });
    render(<ScreenshotSettingsCard />);
    await waitFor(() => {
      expect(screen.getByText("Ctrl+Shift+A")).toBeTruthy();
    });

    fireEvent.click(segButton("贴图"));
    await waitFor(() => {
      expect(calls.some((c) => c.command === "set_setting" && c.args.key === "screenshot_default_action" && c.args.value === "pin")).toBe(true);
    });

    const slider = screen.getByRole("slider") as HTMLInputElement;
    fireEvent.change(slider, { target: { value: "65" } });
    await waitFor(() => {
      expect(calls.some((c) => c.command === "set_setting" && c.args.key === "screenshot_pin_opacity" && c.args.value === "65")).toBe(true);
    });
  });

  it("快捷键录制成功：先 update_screenshot_shortcut 注册，成功后才 set_setting", async () => {
    const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
    invokeMock.mockImplementation(async (command: string, args: Record<string, unknown>) => {
      calls.push({ command, args });
      if (command === "list_all_settings") return { ...SETTINGS_BASE };
      if (command === "list_resource_groups") return GROUPS;
      return undefined;
    });
    render(<ScreenshotSettingsCard />);
    await waitFor(() => {
      expect(screen.getByText("Ctrl+Shift+A")).toBeTruthy();
    });

    // 进入录制态后派发 Ctrl+Shift+S keydown（hook 在 document 捕获阶段收）。
    fireEvent.click(screen.getByRole("button", { name: "录制" }));
    expect(screen.getByText("按下快捷键组合...")).toBeTruthy();
    fireEvent.keyDown(document, {
      key: "s",
      code: "KeyS",
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
    } as KeyboardEvent);

    await waitFor(() => {
      const update = calls.findIndex((c) => c.command === "update_screenshot_shortcut");
      const save = calls.findIndex(
        (c) => c.command === "set_setting" && c.args.key === "shortcut_screenshot",
      );
      expect(update).toBeGreaterThanOrEqual(0);
      expect(save).toBeGreaterThan(update);
      const updateArgs = calls[update].args as { oldShortcut: string; newShortcut: string };
      expect(updateArgs.oldShortcut).toBe("Ctrl+Shift+A");
      expect(updateArgs.newShortcut).toBe("Ctrl+Shift+S");
    });
  });

  it("快捷键注册失败：回滚显示旧组合，不写设置", async () => {
    const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
    invokeMock.mockImplementation(async (command: string, args: Record<string, unknown>) => {
      calls.push({ command, args });
      if (command === "list_all_settings") return { ...SETTINGS_BASE };
      if (command === "list_resource_groups") return GROUPS;
      if (command === "update_screenshot_shortcut") throw new Error("already registered");
      return undefined;
    });
    render(<ScreenshotSettingsCard />);
    await waitFor(() => {
      expect(screen.getByText("Ctrl+Shift+A")).toBeTruthy();
    });

    fireEvent.click(screen.getByRole("button", { name: "录制" }));
    fireEvent.keyDown(document, {
      key: "s",
      code: "KeyS",
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
    } as KeyboardEvent);

    await waitFor(() => {
      expect(screen.getByText("Ctrl+Shift+A")).toBeTruthy();
    });
    expect(calls.some((c) => c.command === "set_setting" && c.args.key === "shortcut_screenshot")).toBe(false);
  });
});
