// runStartupUpdateCheck 启动静默链路回归：无更新不广播、有更新下载安装
// 后广播 update-ready、检查失败静默不抛。downloadAndInstall 单独验百分比
// 折算（Started 总长 + Progress 累计 + Finished 收口）。
import { beforeEach, describe, expect, it, vi } from "vitest";

const { checkMock, emitMock } = vi.hoisted(() => ({
  checkMock: vi.fn(),
  emitMock: vi.fn(),
}));

vi.mock("@tauri-apps/plugin-updater", () => ({
  check: checkMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  emit: emitMock,
}));

import { downloadAndInstall, runStartupUpdateCheck } from "./updater";
import type { Update } from "@tauri-apps/plugin-updater";

function fakeUpdate(overrides: Partial<Record<"version" | "body", string>>, onInstall?: (onEvent: (event: unknown) => void) => void): Update {
  return {
    version: overrides.version ?? "0.2.0",
    body: overrides.body,
    downloadAndInstall: vi.fn((onEvent: (event: unknown) => void) => {
      onInstall?.(onEvent);
      return Promise.resolve();
    }),
  } as unknown as Update;
}

describe("runStartupUpdateCheck", () => {
  beforeEach(() => {
    checkMock.mockReset();
    emitMock.mockReset();
    emitMock.mockResolvedValue(undefined);
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  it("无更新：不广播、不下载", async () => {
    checkMock.mockResolvedValue(null);

    await runStartupUpdateCheck();

    expect(checkMock).toHaveBeenCalledTimes(1);
    expect(emitMock).not.toHaveBeenCalled();
  });

  it("有更新：静默下载安装后广播 update-ready（带版本号）", async () => {
    const update = fakeUpdate({ version: "9.9.9" });
    checkMock.mockResolvedValue(update);

    await runStartupUpdateCheck();

    expect(update.downloadAndInstall).toHaveBeenCalledTimes(1);
    expect(emitMock).toHaveBeenCalledWith("update-ready", { version: "9.9.9" });
  });

  it("检查失败：吞错不打扰启动（仅落日志）", async () => {
    checkMock.mockRejectedValue(new Error("network down"));

    await expect(runStartupUpdateCheck()).resolves.toBeUndefined();
    expect(emitMock).not.toHaveBeenCalled();
    expect(console.error).toHaveBeenCalled();
  });
});

describe("downloadAndInstall 进度折算", () => {
  beforeEach(() => {
    vi.spyOn(console, "error").mockImplementation(() => {});
  });

  it("Started 总长 + Progress 累计折算百分比，Finished 收口 100", async () => {
    const update = fakeUpdate({}, (onEvent) => {
      onEvent({ event: "Started", data: { contentLength: 100 } });
      onEvent({ event: "Progress", data: { chunkLength: 40 } });
      onEvent({ event: "Progress", data: { chunkLength: 70 } });
      onEvent({ event: "Finished" });
    });
    const seen: Array<number | null> = [];

    await downloadAndInstall(update, (p) => seen.push(p.percent));

    expect(seen).toEqual([40, 100, 100]);
  });

  it("无总长：percent 为 null（不定进度）", async () => {
    const update = fakeUpdate({}, (onEvent) => {
      onEvent({ event: "Started", data: {} });
      onEvent({ event: "Progress", data: { chunkLength: 10 } });
      onEvent({ event: "Finished" });
    });
    const seen: Array<number | null> = [];

    await downloadAndInstall(update, (p) => seen.push(p.percent));

    // Started 不上报进度；Progress 无总长传 null，Finished 收口 100。
    expect(seen).toEqual([null, 100]);
  });
});
