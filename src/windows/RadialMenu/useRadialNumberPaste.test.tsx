// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from "vitest";
import { useEffect, useRef } from "react";
import { cleanup, render } from "@testing-library/react";
import type { RadialItem } from "./radialShared";
import type { PasteMode } from "../../utils/pasteMode";

const { useRadialNumberPaste } = await import("./useRadialNumberPaste");

// 与 index.tsx 同构的最小宿主：可见性/搜索词走 ref+effect（渲染期禁改
// ref），focusSearch 复现「呼出即聚焦搜索框」。items 以 id 数组生成桩。
function TestHost({
  itemIds,
  visible,
  searchQuery = "",
  pasteMode = "normal",
  focusSearch = false,
  handleItemPaste,
}: {
  itemIds: string[];
  visible: boolean;
  searchQuery?: string;
  pasteMode?: PasteMode;
  focusSearch?: boolean;
  handleItemPaste: (itemIds: string | string[], terminal?: boolean) => void;
}) {
  const visibleRef = useRef(visible);
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  useEffect(() => { visibleRef.current = visible; }, [visible]);
  useEffect(() => {
    if (focusSearch) searchInputRef.current?.focus();
  }, [focusSearch]);
  const items = itemIds.map((id) => ({
    id,
    content: id,
    type: "text",
    previewAvailable: false,
    dragKind: "none",
    dragSource: "clipboard",
  })) as RadialItem[];
  useRadialNumberPaste({
    visibleRef,
    searchInputRef,
    searchQuery,
    items,
    handleItemPaste,
    pasteLeftClick: pasteMode,
  });
  return <input ref={searchInputRef} aria-label="radial-search" value={searchQuery} readOnly />;
}

function mount(props: Omit<Parameters<typeof TestHost>[0], "handleItemPaste">) {
  const handleItemPaste = vi.fn();
  render(<TestHost {...props} handleItemPaste={handleItemPaste} />);
  return handleItemPaste;
}

/** 在指定目标上派发真实 keydown（cancelable），返回 preventDefault 侦察。 */
function pressKey(init: KeyboardEventInit, target: EventTarget = document) {
  const event = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  const preventDefault = vi.spyOn(event, "preventDefault");
  target.dispatchEvent(event);
  return { preventDefault };
}

function searchInput(): HTMLInputElement {
  return document.querySelector('[aria-label="radial-search"]')!;
}

afterEach(cleanup);

describe("useRadialNumberPaste", () => {
  it("按 1 粘贴第 1 条、按 2 粘贴第 2 条（等同左键主模式）", () => {
    const paste = mount({ itemIds: ["a", "b", "c"], visible: true });
    pressKey({ key: "1" });
    pressKey({ key: "2" });
    expect(paste).toHaveBeenCalledTimes(2);
    expect(paste).toHaveBeenNthCalledWith(1, "a", false);
    expect(paste).toHaveBeenNthCalledWith(2, "b", false);
  });

  it("呼出即聚焦的空搜索框内按数字仍速贴，且吞键不落入输入框", () => {
    const paste = mount({ itemIds: ["a", "b"], visible: true, focusSearch: true });
    const { preventDefault } = pressKey({ key: "1" }, searchInput());
    expect(paste).toHaveBeenCalledWith("a", false);
    expect(preventDefault).toHaveBeenCalled();
  });

  it("搜索词非空时数字归搜索：不粘贴、不吞键", () => {
    const paste = mount({ itemIds: ["a"], visible: true, searchQuery: "v", focusSearch: true });
    const { preventDefault } = pressKey({ key: "1" }, searchInput());
    expect(paste).not.toHaveBeenCalled();
    expect(preventDefault).not.toHaveBeenCalled();
  });

  it("菜单隐藏时不响应数字键", () => {
    const paste = mount({ itemIds: ["a"], visible: false });
    pressKey({ key: "1" });
    expect(paste).not.toHaveBeenCalled();
  });

  it("IME 合成中的数字是选候选，不拦截", () => {
    const paste = mount({ itemIds: ["a"], visible: true, focusSearch: true });
    pressKey({ key: "1", isComposing: true }, searchInput());
    expect(paste).not.toHaveBeenCalled();
  });

  it("组合键（Ctrl/Alt/Shift+数字）不拦截", () => {
    const paste = mount({ itemIds: ["a", "b"], visible: true });
    pressKey({ key: "1", ctrlKey: true });
    pressKey({ key: "1", altKey: true });
    pressKey({ key: "1", metaKey: true });
    pressKey({ key: "!", shiftKey: true });
    expect(paste).not.toHaveBeenCalled();
  });

  it("焦点在其它输入框（非搜索框）时数字归输入，不拦截", () => {
    const paste = mount({ itemIds: ["a"], visible: true });
    const other = document.createElement("input");
    document.body.appendChild(other);
    other.focus();
    const { preventDefault } = pressKey({ key: "1" }, other);
    expect(paste).not.toHaveBeenCalled();
    expect(preventDefault).not.toHaveBeenCalled();
    other.remove();
  });

  it("越界数字（第 N 条不存在）吞键但不粘贴，也不转成搜索词", () => {
    const paste = mount({ itemIds: ["a", "b", "c"], visible: true, focusSearch: true });
    const { preventDefault } = pressKey({ key: "9" }, searchInput());
    expect(paste).not.toHaveBeenCalled();
    expect(preventDefault).toHaveBeenCalled();
  });

  it("终端粘贴模式下数字键按主模式出 terminal=true", () => {
    const paste = mount({ itemIds: ["a"], visible: true, pasteMode: "terminal" });
    pressKey({ key: "1" });
    expect(paste).toHaveBeenCalledWith("a", true);
  });

  it("卸载后监听器随 effect 清理，数字键不再触发粘贴", () => {
    const paste = mount({ itemIds: ["a"], visible: true });
    cleanup();
    pressKey({ key: "1" });
    expect(paste).not.toHaveBeenCalled();
  });
});
