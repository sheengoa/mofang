// @vitest-environment jsdom
// 手机上传入口 hook：工具栏按钮开弹层、未开启一键开启（开启后轮询拿地址
// 出二维码）、已开启显示地址/复制/重生成口令、托盘外部呼出事件打开弹层、
// 「手机上传」分组空态卡渲染。invoke/event 全 mock，i18n 用真实模块
// （zh-CN 文案断言）。pendingOpen 是模块级标记：外部呼出用例放最后防泄漏。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../../i18n";

const { invokeMock, eventHandlers } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  eventHandlers: new Map<string, (payload: unknown) => void>(),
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

import { usePhoneUpload } from "./usePhoneUpload";

const INFO_OFF = { enabled: false, port: 52790, url: "", localIp: "192.168.1.5", token: "tok" };
const INFO_ON = {
  enabled: true,
  port: 52790,
  url: "http://192.168.1.5:52790",
  localIp: "192.168.1.5",
  token: "tok",
};

function Harness(props: { showEmptyCard?: boolean }) {
  const hook = usePhoneUpload({
    showEmptyCard: props.showEmptyCard ?? false,
    closeLibrarySettings: () => {},
  });
  return (
    <>
      {hook.phoneUploadButtonElement}
      {hook.phoneUploadPopoverElement}
      {hook.phoneUploadEmptyCardElement}
    </>
  );
}

describe("usePhoneUpload · 手机上传入口", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    eventHandlers.clear();
  });

  afterEach(cleanup);

  it("未开启：弹层给说明与一键开启，开启后轮询拿地址出二维码", async () => {
    let enabled = false;
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_lan_share_info") return enabled ? INFO_ON : INFO_OFF;
      if (command === "lan_share_qrcode") return "data:image/png;base64,AAA";
      if (command === "set_lan_share_enabled") {
        enabled = true;
        return null;
      }
      return undefined;
    });
    render(<Harness />);

    // 点工具栏按钮开弹层：未开启态有说明与开启按钮，无二维码。
    fireEvent.click(screen.getByRole("button", { name: "手机上传" }));
    expect(screen.getByText("当前未开启。开启后手机扫码即可向资源库传文件（需同一 Wi-Fi）。")).toBeTruthy();
    expect(screen.queryByRole("img")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "开启手机上传" }));
    await waitFor(() => {
      expect(screen.getByRole("img", { name: "上传地址二维码" })).toBeTruthy();
    });
    expect(screen.getByText("http://192.168.1.5:52790")).toBeTruthy();
    expect(invokeMock.mock.calls.some(([command]) => command === "set_lan_share_enabled")).toBe(true);
  });

  it("已开启：弹层显示地址/复制/重生成口令，重生成走命令", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_lan_share_info") return INFO_ON;
      if (command === "lan_share_qrcode") return "data:image/png;base64,AAA";
      if (command === "regenerate_lan_share_token") return null;
      return undefined;
    });
    render(<Harness />);
    fireEvent.click(screen.getByRole("button", { name: "手机上传" }));

    await waitFor(() => {
      expect(screen.getByText("http://192.168.1.5:52790")).toBeTruthy();
    });
    fireEvent.click(screen.getByRole("button", { name: "重新生成口令" }));
    await waitFor(() => {
      expect(invokeMock.mock.calls.some(([command]) => command === "regenerate_lan_share_token")).toBe(true);
    });
  });

  it("分组空态卡：showEmptyCard 时渲染就地二维码面板", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_lan_share_info") return INFO_ON;
      if (command === "lan_share_qrcode") return "data:image/png;base64,AAA";
      return undefined;
    });
    render(<Harness showEmptyCard />);

    expect(screen.getByText("用手机把文件传到这里")).toBeTruthy();
    await waitFor(() => {
      expect(screen.getByRole("img", { name: "上传地址二维码" })).toBeTruthy();
    });
  });

  it("托盘外部呼出：phone-upload-open 事件打开弹层（pendingOpen 挂载消费见上）", async () => {
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "get_lan_share_info") return INFO_ON;
      if (command === "lan_share_qrcode") return "data:image/png;base64,AAA";
      return undefined;
    });
    render(<Harness />);

    // hook 已订阅；模拟 Rust 侧 emit。
    const handler = eventHandlers.get("phone-upload-open");
    expect(handler).toBeTruthy();
    handler?.({});
    await waitFor(() => {
      expect(screen.getByText("http://192.168.1.5:52790")).toBeTruthy();
    });
  });
});
