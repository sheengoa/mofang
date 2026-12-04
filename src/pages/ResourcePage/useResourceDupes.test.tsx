// @vitest-environment jsdom
// useResourceDupes 回归（2026-12-04 重复图审查）：先扫后确认、阈值档位
// 重扫与竞态丢弃（连切只认最后一次口径）、组内删除走删除通道 + 重扫刷新、
// 扫描失败关对话框出警示。
import { act, renderHook, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useResourceDupes } from "./useResourceDupes";

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: invokeMock }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => undefined) }));

const summaryFor = (threshold: number, groupCount = 1) => ({
  groups: Array.from({ length: groupCount }, (_, i) => ({
    minDistance: i === 0 ? 0 : 4,
    items: [
      { id: `keep-${i}`, title: `a-${i}.png`, path: `/lib/a-${i}.png`, createdAt: "" },
      { id: `drop-${i}`, title: `b-${i}.png`, path: `/lib/b-${i}.png`, createdAt: "" },
    ],
  })),
  hashedTotal: 10,
  skippedInvalid: 0,
  threshold,
});

beforeEach(() => {
  invokeMock.mockReset();
});

function setup() {
  const deleteRecords = vi.fn().mockResolvedValue({});
  const cancelResourceSelection = vi.fn();
  const rendered = renderHook(() =>
    useResourceDupes({ deleteRecords, cancelResourceSelection }),
  );
  return { deleteRecords, cancelResourceSelection, ...rendered };
}

describe("useResourceDupes", () => {
  it("openDupes 以默认阈值（标准 5）先扫后确认", async () => {
    invokeMock.mockResolvedValue(summaryFor(5, 2));
    const { result } = setup();
    await act(async () => {
      await result.current.openDupes();
    });
    expect(invokeMock).toHaveBeenCalledWith("find_duplicate_image_groups", { threshold: 5 });
    expect(result.current.dupesDialogElement.props.open).toBe(true);
    expect(result.current.dupesDialogElement.props.summary.groups).toHaveLength(2);
  });

  it("阈值连切：迟到的旧扫描被丢弃，只认最后一次口径", async () => {
    // 严格(2) 慢、宽松(8) 快：宽松先回，严格后回——最终 summary 必须是
    // 宽松的（threshold 8），checking 复位。
    invokeMock.mockImplementation(async (_cmd: string, args: { threshold: number }) => {
      if (args.threshold === 2) {
        await new Promise((resolve) => setTimeout(resolve, 80));
        return summaryFor(2, 9);
      }
      return summaryFor(8, 1);
    });
    const { result } = setup();
    await act(async () => {
      await result.current.openDupes();
    });
    await act(async () => {
      await result.current.dupesDialogElement.props.onThresholdChange(2);
    });
    await act(async () => {
      await result.current.dupesDialogElement.props.onThresholdChange(8);
    });
    await waitFor(() => {
      expect(result.current.dupesDialogElement.props.checking).toBe(false);
    });
    expect(result.current.dupesDialogElement.props.summary.threshold).toBe(8);
    expect(result.current.dupesDialogElement.props.summary.groups).toHaveLength(1);
  });

  it("组内删除走删除通道（进回收站）后重扫刷新", async () => {
    invokeMock.mockResolvedValue(summaryFor(5, 1));
    const { result, deleteRecords, cancelResourceSelection } = setup();
    await act(async () => {
      await result.current.openDupes();
    });
    await act(async () => {
      await result.current.dupesDialogElement.props.onDeleteItems(["drop-0"]);
    });
    expect(deleteRecords).toHaveBeenCalledWith(["drop-0"]);
    expect(cancelResourceSelection).toHaveBeenCalled();
    // 删除后重扫：两次扫描调用（首次 + 删除后刷新）
    expect(invokeMock).toHaveBeenCalledTimes(2);
  });

  it("扫描失败关对话框并出警示", async () => {
    invokeMock.mockRejectedValue("库不可用");
    const { result } = setup();
    await act(async () => {
      await result.current.openDupes();
    });
    expect(result.current.dupesDialogElement.props.open).toBe(false);
    expect(result.current.dupesNoticeElement).not.toBeNull();
  });

  it("删除失败出警示且对话框保持打开", async () => {
    invokeMock.mockResolvedValue(summaryFor(5, 1));
    const { result, deleteRecords } = setup();
    deleteRecords.mockRejectedValue(new Error("busy"));
    await act(async () => {
      await result.current.openDupes();
    });
    await act(async () => {
      await result.current.dupesDialogElement.props.onDeleteItems(["drop-0"]);
    });
    expect(result.current.dupesDialogElement.props.open).toBe(true);
    expect(result.current.dupesNoticeElement).not.toBeNull();
  });
});
