// AI 文本面板（2026-12-04）：流式改写浮层，提示词节点与剧本详情窗共用。
// 交互：预设一键生成（指令+原文投喂）→ 打字机输出 → 替换/插入写回或复制；
// 渠道/模型按入口记忆（留空 = 自动调度，走渠道 text_model → 全局默认链）。
// 生成中关面板即取消（复用生图取消命令）；层规：详情窗 90 < 本面板 150
// < 文件/库选 200 < 确认 1000（portal 到 body，与全部浮层同域比较）。
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { useShallow } from "zustand/react/shallow";
import { Icons } from "../Icons";
import { IosSelect } from "../ui";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import { useSettingsStore } from "../../stores/settingsStore";
import type { AiTextApplyMode, AiTextPanelProps } from "./types";
import { loadAiTextPref, saveAiTextPref, useAiTextStream } from "./useAiTextStream";

export function AiTextPanel({ open, onClose, title, sourceText, presets, prefKey, onApply }: AiTextPanelProps) {
  const { t } = useTranslation();
  const channels = useSettingsStore(useShallow((s) => s.aiChannels.filter((c) => c.enabled)));
  const loadAiChannels = useSettingsStore((s) => s.loadAiChannels);
  const [channelId, setChannelId] = useState("");
  const [model, setModel] = useState("");
  const [custom, setCustom] = useState("");
  const [copied, setCopied] = useState(false);
  const { running, output, error, partial, run, cancel, reset } = useAiTextStream();

  // 打开时装载偏好与渠道列表（幂等；面板入口的页面可能从未进过设置页）。
  useEffect(() => {
    if (!open) return;
    void loadAiChannels();
    void loadAiTextPref(prefKey).then((pref) => {
      setChannelId(pref.channelId);
      setModel(pref.model);
    });
  }, [open, prefKey, loadAiChannels]);

  // Esc 关闭（enabled 门控：关闭态不注册，不与其他弹层抢 Esc）；生成中
  // 关闭 = 取消（避免关掉后白跑整段计费）。
  const requestClose = () => {
    if (running) cancel();
    onClose();
  };
  useEscapeKey(requestClose, open);

  const submit = (instruction: string, system: string) => {
    if (running || !sourceText.trim()) return;
    void saveAiTextPref(prefKey, { channelId, model });
    const extra = custom.trim();
    void run({
      system,
      instruction: extra ? `${instruction}\n\n补充要求：${extra}` : instruction,
      sourceText,
      channelId,
      model,
    });
  };

  const apply = (mode: AiTextApplyMode) => {
    if (!output.trim()) return;
    onApply(output, mode);
    onClose();
    reset();
  };

  const copy = () => {
    void navigator.clipboard.writeText(output).then(() => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    });
  };

  if (!open) return null;
  const sourceEmpty = !sourceText.trim();
  return createPortal(
    <div className="ai-text-overlay" onClick={requestClose}>
      <div className="ai-text-card" onClick={(e) => e.stopPropagation()}>
        <div className="ai-text-head">
          <span className="ai-text-title">{title}</span>
          <button type="button" className="ai-text-close" aria-label={t("common.cancel")} onClick={requestClose}>
            {Icons.close}
          </button>
        </div>
        <div className="ai-text-presets">
          {presets.map((preset) => (
            <button
              key={preset.key}
              type="button"
              className="ui-btn ai-text-preset"
              disabled={running || sourceEmpty}
              onClick={() => submit(preset.instruction, preset.system)}
            >
              {t(preset.labelKey)}
            </button>
          ))}
        </div>
        <div className="ai-text-row">
          <IosSelect
            className="ai-text-channel"
            value={channelId}
            disabled={running}
            options={[
              { value: "", label: t("aiText.channelAuto") },
              ...channels.map((c) => ({ value: c.id, label: c.name })),
            ]}
            onChange={setChannelId}
          />
          <input
            className="settings-input ai-text-model"
            value={model}
            disabled={running}
            placeholder={t("aiText.modelPlaceholder")}
            onChange={(e) => setModel(e.target.value)}
            spellCheck={false}
          />
        </div>
        <textarea
          className="ai-text-custom"
          value={custom}
          disabled={running}
          placeholder={t("aiText.customPlaceholder")}
          onChange={(e) => setCustom(e.target.value)}
          rows={2}
        />
        <textarea
          className="ai-text-output"
          readOnly
          value={output}
          data-streaming={running ? "1" : undefined}
          placeholder={running ? "" : sourceEmpty ? t("aiText.emptySource") : t("aiText.outputPlaceholder")}
        />
        {error && (
          <div className="ui-error" role="alert">
            {error}
            {partial ? ` ${t("aiText.partialKept")}` : ""}
          </div>
        )}
        <div className="ai-text-actions">
          {running ? (
            <button type="button" className="ui-btn ai-text-stop" onClick={cancel}>
              {Icons.close}
              <span>{t("aiText.stop")}</span>
            </button>
          ) : (
            <>
              <button type="button" className="ui-btn" disabled={!output.trim()} onClick={copy}>
                <span>{copied ? t("aiText.copied") : t("aiText.copy")}</span>
              </button>
              <span className="ai-text-spring" />
              <button type="button" className="ui-btn" disabled={!output.trim()} onClick={() => apply("insert")}>
                {t("aiText.insert")}
              </button>
              <button type="button" className="ui-btn-primary" disabled={!output.trim()} onClick={() => apply("replace")}>
                {t("aiText.replace")}
              </button>
            </>
          )}
        </div>
      </div>
    </div>,
    document.body,
  );
}
