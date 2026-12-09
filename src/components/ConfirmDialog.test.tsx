// @vitest-environment jsdom
// 守护测试：确认弹窗对 onConfirm 的统一兜底。删除等异步操作失败时
// onConfirm 会 reject，此前 `void onConfirm()` 直接丢弃 Promise，产生
// Unhandled Rejection 且用户零感知；修复后由弹窗统一接住（可见反馈由
// 调用方在 onConfirm 内呈现），这里钉住三条契约：确认即调用 onConfirm、
// reject 不逃逸到 unhandledrejection、同步抛错同样兜底。
import { act, cleanup, render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../i18n";
import { ConfirmDialog } from "./ConfirmDialog";

// vitest 未开 globals，testing-library 的自动清理不生效，需手动卸载。
afterEach(cleanup);

/** 记录逃逸到 window 的未处理拒绝：兜底生效时应保持为空。 */
function trackUnhandledRejections() {
  const escaped: unknown[] = [];
  const handler = (event: PromiseRejectionEvent) => {
    escaped.push(event.reason);
    event.preventDefault();
  };
  window.addEventListener("unhandledrejection", handler);
  return {
    escaped,
    stop() {
      window.removeEventListener("unhandledrejection", handler);
    },
  };
}

/** 确认按钮在 portal 到 body 的弹窗里，按类名定位（标题与按钮同文案，
 *  按「确认」文字查询会命中多个节点）。 */
function queryConfirmButton(): HTMLButtonElement | null {
  return document.body.querySelector<HTMLButtonElement>("button.dialog-btn.save");
}

describe("ConfirmDialog onConfirm 兜底", () => {
  it("点击确认先取消（关弹窗）再调用 onConfirm", async () => {
    const onConfirm = vi.fn().mockResolvedValue(undefined);
    const onCancel = vi.fn();
    render(<ConfirmDialog message="确定要删除吗？" onConfirm={onConfirm} onCancel={onCancel} />);

    const confirmButton = queryConfirmButton();
    expect(confirmButton).not.toBeNull();
    await act(async () => {
      confirmButton!.click();
      // 兜底链路走微任务，多让一轮事件循环跑完再断言调用序。
      await Promise.resolve();
    });

    expect(onCancel).toHaveBeenCalledTimes(1);
    expect(onConfirm).toHaveBeenCalledTimes(1);
  });

  it("onConfirm reject 不产生未处理拒绝", async () => {
    const tracked = trackUnhandledRejections();
    try {
      // 可观察的 Promise 子类：jsdom 不派发 unhandledrejection，仅凭窗口事件
      // 得到的是恒真的空转断言——直接数确认框有没有挂上 catch，契约才可判定。
      let catchCalls = 0;
      class TrackedPromise<T> extends Promise<T> {
        catch<TResult = never>(
          onRejected?: ((reason: unknown) => TResult | PromiseLike<TResult>) | null,
        ): Promise<T | TResult> {
          catchCalls += 1;
          return super.catch(onRejected);
        }
      }
      const onConfirm = vi.fn(
        () => new TrackedPromise<void>((_resolve, reject) => reject(new Error("delete failed"))),
      );
      render(
        <ConfirmDialog message="确定要删除吗？" onConfirm={onConfirm} onCancel={vi.fn()} />,
      );

      const confirmButton = queryConfirmButton();
      await act(async () => {
        confirmButton!.click();
      });
      expect(catchCalls, "确认框必须给 onConfirm 返回的 Promise 挂上 catch").toBe(1);
      await act(async () => {
        await new Promise<void>((resolve) => window.setTimeout(resolve, 0));
      });

      expect(onConfirm).toHaveBeenCalledTimes(1);
      expect(tracked.escaped).toEqual([]);
    } finally {
      tracked.stop();
    }
  });

  it("onConfirm 同步抛错同样被兜底", async () => {
    const tracked = trackUnhandledRejections();
    try {
      const onConfirm = vi.fn(() => {
        throw new Error("sync boom");
      });
      render(<ConfirmDialog message="确定吗？" onConfirm={onConfirm} onCancel={vi.fn()} />);

      const confirmButton = queryConfirmButton();
      await act(async () => {
        confirmButton!.click();
      });
      await act(async () => {
        await new Promise<void>((resolve) => window.setTimeout(resolve, 0));
      });

      expect(onConfirm).toHaveBeenCalledTimes(1);
      expect(tracked.escaped).toEqual([]);
    } finally {
      tracked.stop();
    }
  });
});
