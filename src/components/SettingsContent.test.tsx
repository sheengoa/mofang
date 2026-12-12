// @vitest-environment jsdom
// 设置容器「快捷键」独立页：截图快捷键行（第 4 行）走统一保存条语义——
// update_screenshot_shortcut 先注册、成功后才 set_setting 落库；注册失败
// 回滚显示且不写设置。invoke 全 mock，store 用真实现（i18n 真实模块，
// zh-CN 文案断言）。快捷键从采集卡移入本页后的行为锁定。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../i18n";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
  emit: vi.fn(async () => {}),
}));

import SettingsContent from "./SettingsContent";
import { useSettingsStore } from "../stores/settingsStore";

const SETTINGS_BASE: Record<string, string> = {
  shortcut_key: "Ctrl+Shift+V",
  shortcut_radial: "",
  shortcut_clipboard_create: "",
  shortcut_screenshot: "Ctrl+Shift+A",
  language: "zh-CN",
};

function mockSettings() {
  invokeMock.mockImplementation(async (command: string, args: Record<string, unknown>) => {
    if (command === "list_all_settings") return { ...SETTINGS_BASE };
    if (command === "get_storage_path") return "C:/storage";
    void args;
    return undefined;
  });
}

/** 快捷键页第 4 行 = 截图快捷键的「录制」按钮。 */
function screenshotRecordButton(): HTMLElement {
  return screen.getAllByRole("button", { name: "录制" })[3];
}

describe("SettingsContent · 快捷键页截图快捷键", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    mockSettings();
    useSettingsStore.setState({
      shortcutKey: "Ctrl+Shift+V",
      radialShortcutKey: "",
      clipboardCreateShortcutKey: "",
      screenshotShortcutKey: "Ctrl+Shift+A",
    });
  });

  afterEach(cleanup);

  it("录制新组合后统一保存：先注册成功才写设置", async () => {
    const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
    invokeMock.mockImplementation(async (command: string, args: Record<string, unknown>) => {
      calls.push({ command, args });
      if (command === "list_all_settings") return { ...SETTINGS_BASE };
      if (command === "get_storage_path") return "C:/storage";
      return undefined;
    });
    render(<SettingsContent />);

    // 切到「快捷键」独立页，截图快捷键（已落库 Ctrl+Shift+A）显示在第 4 行。
    fireEvent.click(screen.getByRole("button", { name: "快捷键" }));
    await waitFor(() => {
      expect(screen.getAllByRole("button", { name: "录制" })).toHaveLength(4);
      expect(screen.getByText("Ctrl+Shift+A")).toBeTruthy();
    });

    // 录制 Ctrl+Shift+S（hook 在 document 捕获阶段收）。
    fireEvent.click(screenshotRecordButton());
    fireEvent.keyDown(document, {
      key: "s",
      code: "KeyS",
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
    } as KeyboardEvent);
    await waitFor(() => {
      expect(screen.getByText("Ctrl+Shift+S")).toBeTruthy();
    });

    // 统一保存条：update_screenshot_shortcut 注册在前，set_setting 落库在后。
    fireEvent.click(screen.getByRole("button", { name: "保存" }));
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

  it("注册失败：回滚显示旧组合，不写设置", async () => {
    const calls: Array<{ command: string; args: Record<string, unknown> }> = [];
    invokeMock.mockImplementation(async (command: string, args: Record<string, unknown>) => {
      calls.push({ command, args });
      if (command === "list_all_settings") return { ...SETTINGS_BASE };
      if (command === "get_storage_path") return "C:/storage";
      if (command === "update_screenshot_shortcut") throw new Error("already registered");
      return undefined;
    });
    render(<SettingsContent />);

    fireEvent.click(screen.getByRole("button", { name: "快捷键" }));
    await waitFor(() => {
      expect(screen.getAllByRole("button", { name: "录制" })).toHaveLength(4);
    });

    fireEvent.click(screenshotRecordButton());
    fireEvent.keyDown(document, {
      key: "s",
      code: "KeyS",
      ctrlKey: true,
      shiftKey: true,
      bubbles: true,
    } as KeyboardEvent);
    await waitFor(() => {
      expect(screen.getByText("Ctrl+Shift+S")).toBeTruthy();
    });

    fireEvent.click(screen.getByRole("button", { name: "保存" }));
    await waitFor(() => {
      // 回滚到旧组合显示。
      expect(screen.getByText("Ctrl+Shift+A")).toBeTruthy();
    });
    expect(calls.some((c) => c.command === "set_setting" && c.args.key === "shortcut_screenshot")).toBe(false);
  });
});
