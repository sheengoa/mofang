// @vitest-environment jsdom
// 守护测试：主窗口搜索框（剪切板/快捷输入/资源三页共用）。Esc 清词与
// 清除按钮交互收口于 useEscClearSearch（径向菜单 RadialSearchBar 同语言），
// 本文件钉组件层接线：角标/按钮显隐、清词回调、冒泡拦截、焦点回归。
import { fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import "../i18n";
import SearchInput from "./SearchInput";

afterEach(() => {
  document.body.innerHTML = "";
  vi.restoreAllMocks();
});

const documentEscCount = () => {
  let count = 0;
  const listener = () => { count += 1; };
  document.addEventListener("keydown", listener);
  return {
    count: () => count,
    done: () => document.removeEventListener("keydown", listener),
  };
};

describe("SearchInput", () => {
  it("无关键词：无清除按钮，Esc 直接冒泡不清词", () => {
    const onChange = vi.fn();
    const probe = documentEscCount();
    render(<SearchInput value="" onChange={onChange} />);
    expect(screen.queryByRole("button")).toBeNull();
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    expect(onChange).not.toHaveBeenCalled();
    expect(probe.count()).toBe(1);
    probe.done();
  });

  it("有关键词：显示 Esc 角标与清除按钮，Esc 清词且不冒泡", () => {
    const onChange = vi.fn();
    const probe = documentEscCount();
    const { container } = render(<SearchInput value="素材" onChange={onChange} />);
    expect(container.querySelector(".search-input-esc")).not.toBeNull();
    const clear = screen.getByRole("button", { name: "清除搜索" });
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    expect(onChange).toHaveBeenCalledWith("");
    expect(probe.count()).toBe(0);
    probe.done();
    // 清除按钮点击同样清词，并把焦点还给输入框
    fireEvent.click(clear);
    expect(onChange).toHaveBeenCalledWith("");
    expect(document.activeElement).toBe(screen.getByRole("textbox"));
  });

  it("IME 合成中的 Escape 属输入法撤销候选：不清词照常冒泡", () => {
    const onChange = vi.fn();
    const probe = documentEscCount();
    render(<SearchInput value="素材" onChange={onChange} />);
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape", isComposing: true });
    expect(onChange).not.toHaveBeenCalled();
    expect(probe.count()).toBe(1);
    probe.done();
  });
});
