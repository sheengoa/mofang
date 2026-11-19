// 径向菜单搜索框：三个 tab 共用的常驻关键词过滤入口（导航栏下方一行，
// 复用主窗口搜索框的视觉源 --chip-bg 与聚焦 accent 光圈）。键盘交互在
// 本组件收口：Enter 粘贴首条命中（onEnter，空结果由调用方判定）、
// Escape 且有关键词时清词并拦截冒泡（不冒泡到 document 的「Esc 收起
// 菜单」处理器；无关键词时不拦截，照常冒泡收起菜单）。
import { type KeyboardEvent, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Icons } from "../Icons";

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
  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key === "Enter") {
      event.preventDefault();
      onEnter();
      return;
    }
    if (event.key === "Escape" && value) {
      // 有关键词先清词；stopPropagation 挡住 document 级「Esc 收起菜单」。
      event.stopPropagation();
      onClear();
    }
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
          aria-label={t("radialMenu.clearSearch")}
          title={t("radialMenu.clearSearch")}
          onClick={(event) => {
            event.stopPropagation();
            onClear();
            inputRef.current?.focus();
          }}
        >
          {Icons.close}
        </button>
      )}
    </div>
  );
}
