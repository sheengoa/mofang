// @vitest-environment jsdom
// 截图与贴图卡（设置 → 采集）：自持久化卡语义——读取缺省、动作/分组/
// 不透明度即时落库。快捷键已移到「快捷键」独立页（SettingsContent.test
// 覆盖其注册/回滚语义）。invoke 全 mock，i18n 用真实模块（zh-CN 文案断言）。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../i18n";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

import { ScreenshotSettingsCard } from "./ScreenshotSettingsCard";

const SETTINGS_BASE: Record<string, string> = {
  screenshot_default_action: "save",
  screenshot_default_group: "",
  screenshot_pin_opacity: "80",
};

const GROUPS = [
  // 与真实 list_resource_groups 契约一致：首节点是库根（name/path 空串）。
  { name: "", path: "", count: 15, children: [] },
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

  it("读取设置表并渲染缺省值（动作/不透明度/分组树）", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "list_all_settings") return { ...SETTINGS_BASE };
      if (command === "list_resource_groups") return GROUPS;
      return undefined;
    });
    render(<ScreenshotSettingsCard />);

    await waitFor(() => {
      expect(segButton("入库").getAttribute("aria-checked")).toBe("true");
    });
    expect(segButton("复制").getAttribute("aria-checked")).toBe("false");
    const slider = screen.getByRole("slider") as HTMLInputElement;
    expect(slider.value).toBe("80");

    // 分组下拉：库根节点（空 path）不得拍平成空白选项——「未分组」已有
    // 专用选项，重复会出现空白行且双勾（实机抓过）。分组选项只有素材/视频/参考。
    fireEvent.click(document.querySelector(".ios-select-trigger")!);
    const options = Array.from(document.querySelectorAll(".ios-select-option"));
    expect(options.map((o) => o.textContent)).toEqual(["未分组（库根）", "素材", "　视频", "参考"]);
    expect(options.filter((o) => o.textContent?.trim() === "")).toHaveLength(0);
    // 单选语义：选中态只允许一个（空值只命中「未分组」专用选项）。
    expect(options.filter((o) => o.classList.contains("selected"))).toHaveLength(1);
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
      expect(segButton("入库").getAttribute("aria-checked")).toBe("true");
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
});
