// AI 文本面板预设（2026-12-04）：两个入口各一组一键动作。指令口径
// 统一「只输出结果本身」——输出直接可写回，用户不用再手动剥离说明文字。
import type { AiTextPreset } from "./types";

/** 提示词节点（自由画布）：扩写 / 精简 / 翻译成英文。 */
export const PROMPT_TEXT_PRESETS: AiTextPreset[] = [
  {
    key: "expand",
    labelKey: "aiText.presetExpand",
    system: "你是资深的 AI 绘画提示词工程师。",
    instruction:
      "把下面的绘画提示词扩写成细节丰富的生图提示词：补全主体特征、环境、光影、构图、艺术风格与画质词；只输出提示词本身，不要任何解释。",
  },
  {
    key: "condense",
    labelKey: "aiText.presetCondense",
    system: "你是资深的 AI 绘画提示词工程师。",
    instruction:
      "精简下面的绘画提示词：保留主体与关键风格，去掉冗余与重复描述；只输出提示词本身，不要任何解释。",
  },
  {
    key: "toEnglish",
    labelKey: "aiText.presetToEnglish",
    system: "你是资深的 AI 绘画提示词工程师。",
    instruction:
      "把下面的提示词翻译成地道的英文生图提示词（与原文的标签/自然语句风格保持一致，专有名词保留）；只输出翻译结果。",
  },
];

/** 剧本纸片（工程画布剧本详情窗）：润色 / 续写 / 精简。 */
export const SCRIPT_TEXT_PRESETS: AiTextPreset[] = [
  {
    key: "polish",
    labelKey: "aiText.presetScriptPolish",
    system: "你是短剧编剧。",
    instruction:
      "润色下面的剧本：情节与人物保持不变，优化对白节奏与画面动作描述，修正错别字；直接输出润色后的全文，不要任何解释。",
  },
  {
    key: "continue",
    labelKey: "aiText.presetScriptContinue",
    system: "你是短剧编剧。",
    instruction:
      "接着下面的剧本自然续写：衔接既有情节与人物语气，只输出续写的新内容，不要重复原文，不要任何解释。",
  },
  {
    key: "condense",
    labelKey: "aiText.presetScriptCondense",
    system: "你是短剧编剧。",
    instruction:
      "压缩下面的剧本：保留主线与关键对白，明显缩短篇幅；直接输出压缩后的全文，不要任何解释。",
  },
];
