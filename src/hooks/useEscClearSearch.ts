import { useCallback, type KeyboardEvent, type MouseEvent, type RefObject } from "react";

/**
 * 搜索框「Esc 清词 + 清除按钮」的共享交互（主窗口 SearchInput 与径向菜单
 * RadialSearchBar 同语言，收口一处——此前两处各写一份已实际分叉：径向侧
 * 漏了 IME 合成守卫，中文输入法撤销候选会把关键词一并清掉）。
 *
 * Escape 且有关键词时清词并拦截冒泡——不让本次 Esc 继续触发弹层关闭等
 * document 级处理器；无关键词时不拦截照常冒泡。IME 合成中的 Escape 属
 * 输入法撤销候选，不在此清词也不拦冒泡。清除按钮点击 stopPropagation
 * （不触发外层点击语义）后清词，并把焦点还给输入框。
 */
export function useEscClearSearch(options: {
  value: string;
  onClear: () => void;
  inputRef?: RefObject<HTMLInputElement | null>;
}) {
  const { value, onClear, inputRef } = options;

  const handleEscClear = useCallback(
    (event: KeyboardEvent<HTMLInputElement>) => {
      if (event.key !== "Escape" || !value || event.nativeEvent.isComposing) return;
      event.stopPropagation();
      onClear();
    },
    [value, onClear],
  );

  const handleClearClick = useCallback(
    (event: MouseEvent<HTMLButtonElement>) => {
      event.stopPropagation();
      onClear();
      inputRef?.current?.focus();
    },
    [onClear, inputRef],
  );

  return { handleEscClear, handleClearClick };
}
