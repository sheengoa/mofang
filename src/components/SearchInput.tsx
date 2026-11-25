import React, { useRef, type KeyboardEvent } from "react";
import { useTranslation } from "react-i18next";
import { Icons } from "./Icons";

interface SearchInputProps {
  placeholder?: string;
  value: string;
  onChange: (value: string) => void;
}

const SearchInput: React.FC<SearchInputProps> = ({
  placeholder = "Search",
  value,
  onChange,
}) => {
  const { t } = useTranslation();
  const inputRef = useRef<HTMLInputElement>(null);

  // 与径向菜单搜索框（RadialSearchBar）同语言：Escape 且有关键词时清词并
  // 拦截冒泡——不让本次 Esc 继续触发弹层关闭等 document 级处理器；无关键
  // 词时不拦截照常冒泡。IME 合成中的 Escape 属输入法撤销候选，不在此清词。
  const handleKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.key !== "Escape" || !value || event.nativeEvent.isComposing) return;
    event.stopPropagation();
    onChange("");
  };

  const handleClear = () => {
    onChange("");
    inputRef.current?.focus();
  };

  return (
    <div className="search-input-container">
      <input
        ref={inputRef}
        className="search-input-field"
        placeholder={placeholder}
        value={value}
        onChange={(e) => onChange(e.target.value)}
        onKeyDown={handleKeyDown}
        type="text"
      />
      <span className="search-input-esc">Esc</span>
      {value && (
        <button
          type="button"
          className="search-input-clear"
          aria-label={t("common.clearSearch")}
          title={t("common.clearSearch")}
          onClick={(event) => {
            event.stopPropagation();
            handleClear();
          }}
        >
          {Icons.close}
        </button>
      )}
      <label className="search-input-label">
        <svg className="search-input-icon" viewBox="0 0 512 512">
          <path d="M416 208c0 45.9-14.9 88.3-40 122.7L502.6 457.4c12.5 12.5 12.5 32.8 0 45.3s-32.8 12.5-45.3 0L330.7 376c-34.4 25.2-76.8 40-122.7 40C93.1 416 0 322.9 0 208S93.1 0 208 0S416 93.1 416 208zM208 352a144 144 0 1 0 0-288 144 144 0 1 0 0 288z" />
        </svg>
      </label>
    </div>
  );
};

export default SearchInput;
