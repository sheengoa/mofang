// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/react";
import { useLibrarySettingsPopover } from "./useLibrarySettingsPopover";

function Probe({ suspendClose, closeSiblings }: { suspendClose?: boolean; closeSiblings?: () => void }) {
  const { open, toggle, buttonRef, popoverRef } = useLibrarySettingsPopover({ suspendClose, closeSiblings });
  return (
    <div>
      <button type="button" ref={buttonRef} onClick={toggle}>
        trigger
      </button>
      {open && (
        <section ref={popoverRef as React.RefObject<HTMLElement>}>
          <span>popover</span>
        </section>
      )}
    </div>
  );
}

describe("useLibrarySettingsPopover", () => {
  afterEach(() => cleanup());

  it("按钮开合；点外部与 Esc 关闭，点弹层内部不关", () => {
    const { getByText, queryByText } = render(<Probe />);
    expect(queryByText("popover")).toBeNull();

    fireEvent.click(getByText("trigger"));
    expect(getByText("popover")).toBeTruthy();

    // 点弹层内部：不关。
    fireEvent.mouseDown(getByText("popover"));
    expect(getByText("popover")).toBeTruthy();

    // 点按钮自身（含在豁免里）：不关。
    fireEvent.mouseDown(getByText("trigger"));
    expect(getByText("popover")).toBeTruthy();

    // 点外部：关。
    fireEvent.mouseDown(document.body);
    expect(queryByText("popover")).toBeNull();

    // Esc 关闭（开 → 按 Esc → 关）。
    fireEvent.click(getByText("trigger"));
    expect(getByText("popover")).toBeTruthy();
    fireEvent.keyDown(document, { key: "Escape" });
    expect(queryByText("popover")).toBeNull();
  });

  it("打开前先收同容器弹层（互斥）", () => {
    const closeSiblings = vi.fn();
    const { getByText } = render(<Probe closeSiblings={closeSiblings} />);
    fireEvent.click(getByText("trigger"));
    expect(closeSiblings).toHaveBeenCalledTimes(1);
    // 已开状态下再点按钮（收起）不触发收兄弟。
    fireEvent.click(getByText("trigger"));
    expect(closeSiblings).toHaveBeenCalledTimes(1);
  });

  it("suspendClose 期间外点与 Esc 都挂起；解除后恢复", () => {
    const { getByText, queryByText, rerender } = render(<Probe suspendClose />);
    fireEvent.click(getByText("trigger"));
    expect(getByText("popover")).toBeTruthy();

    fireEvent.mouseDown(document.body);
    fireEvent.keyDown(document, { key: "Escape" });
    expect(getByText("popover")).toBeTruthy();

    rerender(<Probe suspendClose={false} />);
    fireEvent.mouseDown(document.body);
    expect(queryByText("popover")).toBeNull();
  });
});
