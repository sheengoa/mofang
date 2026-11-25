// @vitest-environment jsdom
// 守护测试：径向菜单搜索框。Esc 清词走 useEscClearSearch 共享交互（与主
// 窗口 SearchInput 同语言，此前本组件缺 IME 合成守卫——中文输入法撤销
// 候选会误清关键词），本文件钉组件层接线：Enter 粘贴首条、Esc 两段式
// （有关键词清词拦冒泡 / 无关键词冒泡收菜单）、清除按钮焦点回归。
import { fireEvent, render, screen } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../../i18n";
import RadialSearchBar from "./RadialSearchBar";

afterEach(() => {
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

function renderBar(value: string, handlers?: { onClear?: () => void; onEnter?: () => void }) {
  const onClear = handlers?.onClear ?? vi.fn();
  const onEnter = handlers?.onEnter ?? vi.fn();
  function Harness() {
    const inputRef = useRef<HTMLInputElement>(null);
    return (
      <RadialSearchBar
        value={value}
        placeholder="搜索"
        inputRef={inputRef}
        onChange={() => {}}
        onClear={onClear}
        onEnter={onEnter}
      />
    );
  }
  const utils = render(<Harness />);
  return { onClear, onEnter, ...utils };
}

const documentEscCount = () => {
  let count = 0;
  const listener = () => { count += 1; };
  document.addEventListener("keydown", listener);
  return {
    count: () => count,
    done: () => document.removeEventListener("keydown", listener),
  };
};

describe("RadialSearchBar", () => {
  it("Enter 触发 onEnter（粘贴首条命中）", () => {
    const onEnter = vi.fn();
    const { onClear } = renderBar("钩子", { onEnter });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter" });
    expect(onEnter).toHaveBeenCalledTimes(1);
    expect(onClear).not.toHaveBeenCalled();
  });

  it("IME 合成中的 Enter 属输入法确认候选：不触发 onEnter（同 Esc 守卫类）", () => {
    const onEnter = vi.fn();
    const { onClear } = renderBar("钩子", { onEnter });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Enter", isComposing: true });
    expect(onEnter).not.toHaveBeenCalled();
    expect(onClear).not.toHaveBeenCalled();
  });

  it("有关键词：Esc 清词并拦截冒泡（不收起菜单），清除按钮焦点回归", () => {
    const probe = documentEscCount();
    const { container, onClear } = renderBar("钩子");
    expect(container.querySelector(".radial-menu-search-esc")).not.toBeNull();
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    expect(onClear).toHaveBeenCalledTimes(1);
    expect(probe.count()).toBe(0);
    probe.done();
    const clear = screen.getByRole("button", { name: "清除搜索" });
    fireEvent.click(clear);
    expect(onClear).toHaveBeenCalledTimes(2);
    expect(document.activeElement).toBe(screen.getByRole("textbox"));
  });

  it("无关键词：Esc 不清词、照常冒泡收起菜单", () => {
    const probe = documentEscCount();
    const { onClear } = renderBar("");
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    expect(onClear).not.toHaveBeenCalled();
    expect(probe.count()).toBe(1);
    probe.done();
  });

  it("IME 合成中的 Escape 属输入法撤销候选：不清词照常冒泡（分叉回归）", () => {
    const probe = documentEscCount();
    const { onClear } = renderBar("钩子");
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape", isComposing: true });
    expect(onClear).not.toHaveBeenCalled();
    expect(probe.count()).toBe(1);
    probe.done();
  });
});
