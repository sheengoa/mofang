// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render } from "@testing-library/react";
import { useBatchSelectionDeleteKey } from "./useBatchSelectionDeleteKey";

function Probe({ active, onDelete }: { active: boolean; onDelete: () => void }) {
  useBatchSelectionDeleteKey({ active, onDelete });
  return (
    <div>
      <input aria-label="search" />
    </div>
  );
}

describe("useBatchSelectionDeleteKey", () => {
  afterEach(() => cleanup());

  it("active 时 Delete 触发删除；修饰键与输入框焦点不触发", () => {
    const onDelete = vi.fn();
    const { getByLabelText, rerender } = render(<Probe active onDelete={onDelete} />);

    fireEvent.keyDown(window, { key: "Delete" });
    expect(onDelete).toHaveBeenCalledTimes(1);

    fireEvent.keyDown(window, { key: "Delete", ctrlKey: true });
    fireEvent.keyDown(window, { key: "Backspace" });
    expect(onDelete).toHaveBeenCalledTimes(1);

    // 焦点在输入框时事件从输入框冒泡：不触发（编辑语义优先）。
    const input = getByLabelText("search");
    input.focus();
    fireEvent.keyDown(input, { key: "Delete" });
    expect(onDelete).toHaveBeenCalledTimes(1);
    input.blur();
    fireEvent.keyDown(window, { key: "Delete" });
    expect(onDelete).toHaveBeenCalledTimes(2);

    // 非 active：不监听。
    rerender(<Probe active={false} onDelete={onDelete} />);
    fireEvent.keyDown(window, { key: "Delete" });
    expect(onDelete).toHaveBeenCalledTimes(2);
  });
});
