// @vitest-environment jsdom
// 守护测试：搜索框「Esc 清词 + 清除按钮」共享交互（主窗口 SearchInput 与
// 径向菜单 RadialSearchBar 同语言收口）。重点钉住三类契约：有关键词才
// 清词并拦冒泡 / IME 合成中的 Escape 不清词也不拦冒泡（径向侧曾漏守卫，
// 输入法撤销候选误清关键词）/ 清除按钮点击后焦点还给输入框。
import { createEvent, fireEvent } from "@testing-library/dom";
import { cleanup, render } from "@testing-library/react";
import { useRef } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useEscClearSearch } from "./useEscClearSearch";

afterEach(cleanup);

// 组装受控环境：document 级 Esc 监听模拟「弹层关闭」处理器（径向菜单的
// Esc 收起菜单同款），harness 把 handler 真正接到 input 上再派发事件。
function setup(value: string) {
  const onClear = vi.fn();
  const documentEsc = vi.fn();
  document.addEventListener("keydown", documentEsc);
  function Harness() {
    const inputRef = useRef<HTMLInputElement>(null);
    const { handleEscClear, handleClearClick } = useEscClearSearch({ value, onClear, inputRef });
    return (
      <div>
        <input ref={inputRef} onKeyDown={handleEscClear} />
        <button type="button" onClick={handleClearClick}>×</button>
      </div>
    );
  }
  const { container } = render(<Harness />);
  const input = container.querySelector("input")!;
  const button = container.querySelector("button")!;
  return {
    onClear,
    documentEsc,
    input,
    button,
    done: () => document.removeEventListener("keydown", documentEsc),
  };
}

const fireEsc = (input: HTMLInputElement, composing = false) => {
  const event = createEvent.keyDown(input, { key: "Escape", isComposing: composing });
  fireEvent(input, event);
  return event;
};

describe("useEscClearSearch", () => {
  it("有关键词时 Escape 清词并拦截冒泡（document 收起弹层不触发）", () => {
    const { onClear, documentEsc, input, done } = setup("关键词");
    fireEsc(input);
    expect(onClear).toHaveBeenCalledTimes(1);
    expect(documentEsc).not.toHaveBeenCalled();
    done();
  });

  it("无关键词时 Escape 不清词、照常冒泡（收起弹层仍触发）", () => {
    const { onClear, documentEsc, input, done } = setup("");
    fireEsc(input);
    expect(onClear).not.toHaveBeenCalled();
    expect(documentEsc).toHaveBeenCalledTimes(1);
    done();
  });

  it("IME 合成中的 Escape 是输入法撤销候选：不清词也不拦冒泡", () => {
    const { onClear, documentEsc, input, done } = setup("关键词");
    fireEsc(input, true);
    expect(onClear).not.toHaveBeenCalled();
    expect(documentEsc).toHaveBeenCalledTimes(1);
    done();
  });

  it("清除按钮：stopPropagation 后清词，焦点还给输入框", () => {
    const { onClear, input, button } = setup("关键词");
    input.focus();
    expect(document.activeElement).toBe(input);
    const clickEvent = createEvent.click(button);
    const stopSpy = vi.spyOn(clickEvent, "stopPropagation");
    fireEvent(button, clickEvent);
    expect(stopSpy).toHaveBeenCalled();
    expect(onClear).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(input);
  });
});
