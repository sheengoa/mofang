import { useTranslation } from "react-i18next";
import { Segmented } from "./Segmented";

interface ToggleProps {
  checked: boolean;
  onChange: (next: boolean) => void;
  disabled?: boolean;
  /** 无障碍名称（开/关标签已可见） */
  ariaLabel?: string;
}

// 设置页开关基准：布尔双态复用 Segmented 开/关两段（灰槽白卡，与语言/主题
// 等分段选择器同形态，2026-11-15 用户定案统一，原 40×24 滑动开关退役）。
// 样式见 styles/ui.css 的 .ui-seg；禁止再手写第二套开关。壳层固定阻断点击
// 冒泡：嵌在可点击行（如 AI 渠道列表行）内时不会触发行动作。
export function Toggle({ checked, onChange, disabled, ariaLabel }: ToggleProps) {
  const { t } = useTranslation();
  return (
    <span className="ui-toggle" onClick={(e) => e.stopPropagation()}>
      <Segmented
        value={checked ? "on" : "off"}
        options={[
          { value: "on", label: t("common.on") },
          { value: "off", label: t("common.off") },
        ]}
        onChange={(next) => onChange(next === "on")}
        ariaLabel={ariaLabel}
        disabled={disabled}
      />
    </span>
  );
}
