// 径向菜单搜索框：三个 tab 共用的常驻关键词过滤入口（导航栏下方一行，
// 复用主窗口搜索框的视觉源 --chip-bg 与聚焦 accent 光圈）。键盘交互在
// 本组件收口：Enter 粘贴首条命中（onEnter，空结果由调用方判定；IME 合成
// 中的 Enter 属输入法确认候选，不触发粘贴）、Escape 清词走 useEscClearSearch
// 共享交互（含 IME 合成守卫与冒泡拦截，与主窗口 SearchInput 同语言；
// 无关键词时不拦截，照常冒泡收起菜单）。
import { type KeyboardEvent, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { useEscClearSearch } from "../../hooks/useEscClearSearch";
import { Icons } from "../../components/Icons";

interface RadialSearchBarProps {
  value: string;
  placeholder: string;
  inputRef: RefObject<HTMLInputElement | null>;
  onChange: (value: string) => void;
  onClear: () => void;
  onEnter: () => void;
}

export default function RadialSearchBar({
  value,
  placeholder,
  inputRef,
  onChange,
  onClear,
  onEnter,
}: RadialSearchBarProps) {
  const { t } = useTranslation();
  const { handleEscClear, handleClearClick } = useEscClearSearch({ value, onClear, inputRef });
  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter" && !event.nativeEvent.isComposing) {
      event.preventDefault();
      onEnter();
      return;
    }
    handleEscClear(event);
  };

  return (
    <div className={`radial-menu-search${value ? " has-value" : ""}`}>
      <span className="radial-menu-search-icon">{Icons.search}</span>
      <input
        ref={inputRef}
        type="text"
        placeholder={placeholder}
        value={value}
        onChange={(event) => onChange(event.target.value)}
        onKeyDown={handleKeyDown}
      />
      <span className="radial-menu-search-esc">Esc</span>
      {value && (
        <button
          type="button"
          className="radial-menu-search-clear"
          aria-label={t("common.clearSearch")}
          title={t("common.clearSearch")}
          onClick={handleClearClick}
        >
          {Icons.close}
        </button>
      )}
    </div>
  );
}
