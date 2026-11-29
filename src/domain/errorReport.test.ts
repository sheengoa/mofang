// domain/errorReport 单测：上报出口的参数形状与截断策略，以及
// 「崩溃路径上不能再抛」的自吞错语义。

import { beforeEach, describe, expect, it, vi } from "vitest";

const { invokeMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

import { openCrashLogDir, reportRenderCrash } from "./errorReport";

describe("errorReport 上报出口", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(null);
  });

  it("Error 形态：message/stack/location 原样透传", () => {
    const error = new Error("boom");
    error.stack = "Error: boom\n    at render (App.tsx:1:1)";

    reportRenderCrash(error, "react-render");

    expect(invokeMock).toHaveBeenCalledWith("report_frontend_error", {
      message: "boom",
      location: "react-render",
      stack: "Error: boom\n    at render (App.tsx:1:1)",
    });
  });

  it("非 Error 形态：String() 兜底，无栈传 undefined", () => {
    reportRenderCrash("纯字符串崩溃", "react-render");

    expect(invokeMock).toHaveBeenCalledWith("report_frontend_error", {
      message: "纯字符串崩溃",
      location: "react-render",
      stack: undefined,
    });
  });

  it("超长栈截断到 8KB 上限（与 Rust 侧 clamp_str 对齐）", () => {
    const error = new Error("huge");
    error.stack = "x".repeat(20_000);

    reportRenderCrash(error, "react-render");

    const stack = invokeMock.mock.calls[0][1].stack as string;
    expect(stack.length).toBe(8192);
  });

  it("invoke 拒绝被吞掉（上报失败绝不扩散）", () => {
    invokeMock.mockRejectedValue(new Error("no backend"));

    expect(() => reportRenderCrash(new Error("boom"), "react-render")).not.toThrow();
  });

  it("invoke 抛出同步异常也被吞掉（strict mock reject 同语义）", () => {
    invokeMock.mockImplementation(() => {
      throw new Error("sync failure");
    });

    expect(() => reportRenderCrash(new Error("boom"), "react-render")).not.toThrow();
  });

  it("openCrashLogDir 调用 open 命令，失败静默", () => {
    openCrashLogDir();
    expect(invokeMock).toHaveBeenCalledWith("open_crash_log_dir");

    invokeMock.mockRejectedValue(new Error("cannot open"));
    expect(() => openCrashLogDir()).not.toThrow();
  });
});
