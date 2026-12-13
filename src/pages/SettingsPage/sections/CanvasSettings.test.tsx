// @vitest-environment jsdom
// 画布设置页「Key 需要重新输入」状态（2026-12-05 Key 封存）：后端对解不开
// 的 Key 回 apiKeyLocked（不回掩码），设置页提示重新输入；重新输入并失焦
// 保存后用返回的列表整体替换，提示消失。invoke 全 mock，store 用真实现。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../../i18n";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(async () => () => {}),
  emit: vi.fn(async () => {}),
}));

import { CanvasSettings } from "./CanvasSettings";
import { useSettingsStore, type AiChannel } from "../../../stores/settingsStore";

const LOCKED_NOTE = "这把密钥是在其他电脑或系统账户下保存的，本机无法解密。重新输入并保存后即可恢复使用。";

function channel(overrides: Partial<AiChannel>): AiChannel {
  return {
    id: "ch-1",
    name: "迁移来的渠道",
    protocol: "openai",
    baseUrl: "https://api.example.com",
    apiKeyPreview: "",
    apiKeySet: true,
    apiKeyLocked: true,
    model: "gpt-image-1",
    textModel: "gpt-4o",
    price: null,
    currency: "$",
    enabled: true,
    status: "normal",
    lastError: "",
    lastLatencyMs: null,
    lastTestedAt: "",
    cooldownUntilMs: 0,
    sortOrder: 0,
    proxy: "",
    ...overrides,
  };
}

/** 渠道头（手风琴开关）：按渠道名定位（可访问名由名称 / 协议 / 地址等拼成）。 */
function summaryOf(name: string): HTMLElement {
  return screen.getByRole("button", { name: (accessible) => accessible.includes(name) });
}

/** 字段标签旁的说明（<em> · 文案</em>）：按片段匹配，避开前缀圆点与空格。 */
function emHint(fragment: string): HTMLElement | null {
  return (
    screen.queryAllByText(
      (_, element) => element?.tagName === "EM" && (element.textContent ?? "").includes(fragment),
    )[0] ?? null
  );
}

describe("CanvasSettings · Key 需要重新输入", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    useSettingsStore.setState({ aiChannels: [] });
  });

  afterEach(cleanup);

  it("解不开的 Key：不显示掩码，提示重新输入", async () => {
    invokeMock.mockImplementation(async (command: string) =>
      command === "list_ai_channels" ? [channel({})] : undefined,
    );
    render(<CanvasSettings />);

    await waitFor(() => {
      expect(summaryOf("迁移来的渠道")).toBeTruthy();
    });
    fireEvent.click(summaryOf("迁移来的渠道"));

    expect(screen.getByText(LOCKED_NOTE)).toBeTruthy();
    expect(emHint("无法在本机解密")).toBeTruthy();
    expect(emHint("已保存，留空表示不修改")).toBeNull();
    const keyInput = screen.getByPlaceholderText("请重新输入 API Key");
    expect((keyInput as HTMLInputElement).value).toBe("");
  });

  it("重新输入并失焦保存：以新 Key 提交，返回的列表替换后提示消失", async () => {
    const calls: Array<{ command: string; args: unknown }> = [];
    invokeMock.mockImplementation(async (command: string, args: unknown) => {
      calls.push({ command, args });
      if (command === "list_ai_channels") return [channel({})];
      if (command === "update_ai_channel") {
        return [channel({ apiKeyPreview: "sk-new-...1234", apiKeyLocked: false })];
      }
      return undefined;
    });
    render(<CanvasSettings />);

    await waitFor(() => {
      expect(summaryOf("迁移来的渠道")).toBeTruthy();
    });
    fireEvent.click(summaryOf("迁移来的渠道"));
    const keyInput = screen.getByPlaceholderText("请重新输入 API Key");
    fireEvent.change(keyInput, { target: { value: "sk-new-key-1234" } });
    fireEvent.blur(keyInput);

    await waitFor(() => {
      expect(screen.queryByText(LOCKED_NOTE)).toBeNull();
    });
    expect(emHint("已保存，留空表示不修改")).toBeTruthy();
    const update = calls.find((call) => call.command === "update_ai_channel");
    expect(update).toBeTruthy();
    expect((update!.args as { apiKey?: string }).apiKey).toBe("sk-new-key-1234");
    expect(screen.getByPlaceholderText("sk-new-...1234")).toBeTruthy();
  });

  it("正常的 Key：照旧显示掩码与「已保存」，没有重新输入提示", async () => {
    invokeMock.mockImplementation(async (command: string) =>
      command === "list_ai_channels"
        ? [channel({ apiKeyPreview: "sk-ente...gain", apiKeyLocked: false })]
        : undefined,
    );
    render(<CanvasSettings />);

    await waitFor(() => {
      expect(summaryOf("迁移来的渠道")).toBeTruthy();
    });
    fireEvent.click(summaryOf("迁移来的渠道"));

    expect(screen.queryByText(LOCKED_NOTE)).toBeNull();
    expect(emHint("无法在本机解密")).toBeNull();
    expect(emHint("已保存，留空表示不修改")).toBeTruthy();
    expect(screen.getByPlaceholderText("sk-ente...gain")).toBeTruthy();
  });
});
