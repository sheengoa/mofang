// AI 文本面板共享类型（组件文件 react-refresh 纯组件导出约定：类型与
// 非组件导出独立成文件，2026-12-04 文本 AI 接入）。

/** 预设动作：一键把「指令 + 原文」投给文本模型。 */
export interface AiTextPreset {
  /** 稳定键（记忆与测试定位）。 */
  key: string;
  /** 按钮文案的 i18n 键。 */
  labelKey: string;
  /** 系统提示（角色设定）。 */
  system: string;
  /** 用户指令（面板会自动拼接原文）。 */
  instruction: string;
}

/** 结果写回方式：替换原文 / 插入（位置语义由入口自定）。 */
export type AiTextApplyMode = "replace" | "insert";

export interface AiTextPanelProps {
  open: boolean;
  onClose: () => void;
  /** 面板标题（入口自行翻译）。 */
  title: string;
  /** 送改写的原文。 */
  sourceText: string;
  presets: AiTextPreset[];
  /** 渠道/模型偏好记忆键（每入口独立，settings ai_text_pref:<key>）。 */
  prefKey: string;
  /** 应用结果；应用后面板自动关闭。 */
  onApply: (text: string, mode: AiTextApplyMode) => void;
}
