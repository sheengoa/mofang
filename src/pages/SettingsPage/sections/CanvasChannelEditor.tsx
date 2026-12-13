// 画布设置的渠道编辑件（自 CanvasSettings 拆出）：渠道行（可拖拽排序 +
// 互斥手风琴编辑 + 模型清单拉取 + 限流冷却状态显示）与列表尾部的新建渠
// 道表单。装配层——拖拽上下文、展开状态（含 "__new__"）、测速/删除确认
// ——在 CanvasSettings.tsx；Key 不回传前端，编辑表单 Key 留空 = 保留原值。
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { useSortable } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { isValidProxy } from "../../../utils/proxyUrl";
import { useSettingsStore, type AiChannel, type AiChannelInput } from "../../../stores/settingsStore";
import { Icons } from "../../../components/Icons";
import { IosSelect, Segmented, Toggle } from "../../../components/ui";
import { formatRemaining, useCooldownNow } from "./useCooldownNow";

// ── 渠道行（可拖拽排序） ──

export function ChannelRow({
  channel,
  open,
  testing,
  onToggle,
  onEnabledChange,
  onDelete,
  onTest,
  onRestore,
}: {
  channel: AiChannel;
  open: boolean;
  testing: boolean;
  onToggle: () => void;
  onEnabledChange: (enabled: boolean) => void;
  onDelete: () => void;
  onTest: () => void;
  onRestore: () => void;
}) {
  const { t } = useTranslation();
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({
    id: channel.id,
  });
  const [showKey, setShowKey] = useState(false);
  // 展开编辑为本地表单：装载/切换渠道时以外部值重挂（key=渠道 id），与
  // 节点参数输入同惯例（失焦提交，不吃快速输入的字）。
  const [name, setName] = useState(channel.name);
  const [protocol, setProtocol] = useState(channel.protocol);
  const [baseUrl, setBaseUrl] = useState(channel.baseUrl);
  const [apiKey, setApiKey] = useState("");
  const [model, setModel] = useState(channel.model);
  const [textModel, setTextModel] = useState(channel.textModel);
  const [priceText, setPriceText] = useState(channel.price == null ? "" : String(channel.price));
  const [currency, setCurrency] = useState(channel.currency);
  const [proxy, setProxy] = useState(channel.proxy);
  const [error, setError] = useState("");
  const updateAiChannel = useSettingsStore((s) => s.updateAiChannel);
  const listAiModels = useSettingsStore((s) => s.listAiModels);
  // 模型清单拉取（2026-11-18「获取模型列表」）：弹层 portal 到窗口层防表单
  // overflow 裁切（与画布 ParamCombo 同配方）；条目点选即提交，不依赖 blur。
  // 2026-12-04 文本模型列：弹层复用一份，popTarget 区分写回哪个模型字段。
  const [fetchingModels, setFetchingModels] = useState(false);
  const [modelPop, setModelPop] = useState<null | "image" | "text">(null);
  const [fetchedModels, setFetchedModels] = useState<string[]>([]);
  const [modelAnchor, setModelAnchor] = useState<{ left: number; top: number; width: number } | null>(null);
  const modelRowRef = useRef<HTMLDivElement | null>(null);
  const textModelRowRef = useRef<HTMLDivElement | null>(null);

  // 行首状态优先级：测速中 → 转圈；限流冷却中 → 橙点 + 倒计时（悬停
  // 见触发原因）；自动停用 → 红点 +「已自动停用」徽标；最近一次测速
  // 失败 → 红点「失败」；有延迟 → 绿点；从未测速 → 灰点。冷却此前在
  // 设置页完全不可见（lastError 非空还被误显示成「测速失败」，2026-11-06
  // 用户反馈即此），现于 latency 位显示剩余时间并配「恢复」按钮。
  const nowMs = useCooldownNow(channel.cooldownUntilMs);
  const cooling = !testing && channel.cooldownUntilMs > nowMs;
  const disabled = channel.status === "auto_disabled";
  const failed = !testing && !cooling && channel.lastError !== "";
  // 冷却/停用同属暂不可用：行整体弱化（与手动停用 dim 同语言）。
  const dimmed = !channel.enabled || disabled || cooling;
  const latencyText = testing
    ? t("settings.canvas.testing")
    : cooling
      ? `${t("settings.canvas.cooling")} ${formatRemaining(channel.cooldownUntilMs - nowMs)}`
      : failed
        ? t("settings.canvas.testFailed")
        : channel.lastLatencyMs == null
          ? t("settings.canvas.untested")
          : `${channel.lastLatencyMs} ms`;
  const latencyClass = testing
    ? " testing"
    : cooling
      ? " cool"
      : failed
        ? " off"
        : channel.lastLatencyMs == null ? " none" : " ok";
  const dotClass = testing
    ? " testing"
    : cooling
      ? " cool"
      : failed
        ? " bad"
        : channel.lastLatencyMs == null ? " none" : " ok";

  // 提交（overrides 供清单点选绕过 blur 直接落值：setState 后闭包仍是
  // 旧值，重渲染前主动提交必须显式带上新值）。
  const submit = async (overrides?: { model?: string; textModel?: string }) => {
    setError("");
    const modelValue = overrides?.model ?? model;
    const textModelValue = overrides?.textModel ?? textModel;
    // 无变更不提交：blur 逐字段触发，原样提交会顺带把后端的故障状态
    //（auto_disabled / last_error / 测速记录）重置掉。
    const price = priceText.trim() === "" ? null : Number.parseFloat(priceText);
    const priceDirty = priceText.trim() === ""
      ? channel.price != null
      : !Number.isFinite(price) || (price as number) !== channel.price;
    const proxyTrimmed = proxy.trim();
    if (
      name === channel.name &&
      protocol === channel.protocol &&
      baseUrl === channel.baseUrl &&
      apiKey.trim() === "" &&
      modelValue === channel.model &&
      textModelValue === channel.textModel &&
      currency === channel.currency &&
      proxyTrimmed === channel.proxy &&
      !priceDirty
    ) {
      return;
    }
    if (priceText.trim() !== "" && (!Number.isFinite(price) || (price as number) < 0)) {
      setError(t("settings.canvas.priceInvalid"));
      return;
    }
    if (!isValidProxy(proxyTrimmed)) {
      setError(t("settings.canvas.proxyInvalid"));
      return;
    }
    try {
      await updateAiChannel(channel.id, {
        name,
        protocol,
        baseUrl,
        apiKey: apiKey.trim() === "" ? null : apiKey.trim(),
        model: modelValue,
        textModel: textModelValue,
        price,
        currency,
        proxy: proxyTrimmed,
      });
    } catch (e) {
      setError(String(e));
    }
  };

  // 外点关闭清单弹层（捕获阶段同 ParamCombo；portal 弹层内点击放行）。
  useEffect(() => {
    if (!modelPop) return;
    const onDown = (e: PointerEvent) => {
      const target = e.target as Node;
      if (modelRowRef.current?.contains(target)) return;
      if (textModelRowRef.current?.contains(target)) return;
      const pop = document.querySelector(".canvas-model-pop");
      if (pop?.contains(target)) return;
      setModelPop(null);
    };
    window.addEventListener("pointerdown", onDown, true);
    return () => window.removeEventListener("pointerdown", onDown, true);
  }, [modelPop]);

  /** 拉取清单并就地弹出（每次拉取新鲜值——渠道 Key/代理可能刚改过）。
   *  target 决定点选后写回生图模型还是文本模型。 */
  const toggleModelList = async (target: "image" | "text") => {
    if (modelPop === target) {
      setModelPop(null);
      return;
    }
    const rect = (target === "image" ? modelRowRef : textModelRowRef).current?.getBoundingClientRect();
    if (!rect) return;
    setFetchingModels(true);
    setError("");
    try {
      const list = await listAiModels(channel.id);
      setModelAnchor({ left: rect.left, top: rect.bottom + 4, width: rect.width });
      setModelPop(target);
      setFetchedModels(list);
    } catch (e) {
      setError(String(e));
    } finally {
      setFetchingModels(false);
    }
  };

  const pickModel = (m: string) => {
    const target = modelPop;
    setModelPop(null);
    if (target === "text") {
      setTextModel(m);
      void submit({ textModel: m });
    } else {
      setModel(m);
      void submit({ model: m });
    }
  };

  return (
    <div
      ref={setNodeRef}
      className={`canvas-ch${open ? " open" : ""}${dimmed ? " dim" : ""}${isDragging ? " dragging" : ""}`}
      style={{ transform: CSS.Transform.toString(transform), transition }}
    >
      <div className="canvas-ch-head">
        <button
          type="button"
          className="canvas-ch-grip"
          aria-label={t("settings.canvas.dragHandle")}
          {...attributes}
          {...listeners}
        >
          {Icons.drag}
        </button>
        <button type="button" className="canvas-ch-summary" onClick={onToggle}>
          <span className={`canvas-dot${dotClass}`} />
          <span className="canvas-ch-txt">
            <span className="canvas-ch-name-row">
              <span className="canvas-ch-name">{channel.name}</span>
              <span className={`canvas-tag ${channel.protocol === "gemini" ? "gemini" : "openai"}`}>
                {channel.protocol === "gemini" ? t("settings.canvas.protocolGemini") : t("settings.canvas.protocolOpenai")}
              </span>
            </span>
            <span className="canvas-ch-sub">
              {channel.baseUrl.replace(/^https?:\/\//, "")}
              {" · "}
              {channel.model || t("settings.canvas.globalModel")}
              {" · "}
              {channel.price == null
                ? t("settings.canvas.noPrice")
                : `${channel.currency}${channel.price}/${t("settings.canvas.perImage")}`}
            </span>
          </span>
          {channel.status === "auto_disabled" && channel.lastError && (
            <span className="canvas-lat off" title={channel.lastError}>{t("settings.canvas.autoDisabled")}</span>
          )}
          <span className={`canvas-lat${latencyClass}`}>{latencyText}</span>
        </button>
        {/* 恢复按钮是摘要按钮的兄弟而非子节点：button 不可嵌套 button
            （HTML 不合法，React 嵌套告警）。兄弟层级天然不触发摘要的
            onToggle，无需 stopPropagation。 */}
        {(cooling || disabled || failed) && (
          <button
            type="button"
            className="canvas-ch-restore"
            title={channel.lastError || undefined}
            onClick={onRestore}
          >
            {t("settings.canvas.restore")}
          </button>
        )}
        <Toggle
          checked={channel.enabled}
          onChange={onEnabledChange}
          ariaLabel={channel.name}
        />
        <span className="canvas-chev">{Icons.chevronRight}</span>
      </div>
      {open && (
        <div className="canvas-ch-body">
          <div className="canvas-form-grid">
            <div className="canvas-field">
              <span className="canvas-field-label">{t("settings.canvas.fieldName")}</span>
              <input className="settings-input" value={name} onChange={(e) => setName(e.target.value)} onBlur={() => void submit()} />
            </div>
            <div className="canvas-field">
              <span className="canvas-field-label">{t("settings.canvas.fieldProtocol")}</span>
              <Segmented
                value={protocol}
                options={[
                  { value: "openai", label: t("settings.canvas.protocolOpenai") },
                  { value: "gemini", label: t("settings.canvas.protocolGemini") },
                ]}
                onChange={setProtocol}
                ariaLabel={t("settings.canvas.fieldProtocol")}
              />
            </div>
            <div className="canvas-field full">
              <span className="canvas-field-label">
                {t("settings.canvas.fieldBaseUrl")}
                <em> · {t("settings.canvas.baseUrlHint")}</em>
              </span>
              <input
                className="settings-input canvas-mono"
                value={baseUrl}
                onChange={(e) => setBaseUrl(e.target.value)}
                onBlur={() => void submit()}
                spellCheck={false}
              />
            </div>
            <div className="canvas-field full">
              <span className="canvas-field-label">
                {t("settings.canvas.fieldProxy")}
                <em> · {t("settings.canvas.proxyHint")}</em>
              </span>
              <input
                className="settings-input canvas-mono"
                value={proxy}
                placeholder={t("settings.canvas.proxyPlaceholder")}
                onChange={(e) => setProxy(e.target.value)}
                onBlur={() => void submit()}
                spellCheck={false}
              />
            </div>
            <div className="canvas-field full">
              <span className="canvas-field-label">
                {t("settings.canvas.fieldApiKey")}
                <em>
                  {" · "}
                  {channel.apiKeyLocked
                    ? t("settings.canvas.apiKeyLocked")
                    : channel.apiKeySet
                      ? t("settings.canvas.apiKeyKeep")
                      : t("settings.canvas.apiKeyMissing")}
                </em>
              </span>
              <div className="canvas-key-wrap">
                <input
                  className="settings-input canvas-mono"
                  type={showKey ? "text" : "password"}
                  value={apiKey}
                  placeholder={
                    channel.apiKeyLocked
                      ? t("settings.canvas.apiKeyLockedPlaceholder")
                      : channel.apiKeySet
                        ? channel.apiKeyPreview
                        : ""
                  }
                  onChange={(e) => setApiKey(e.target.value)}
                  onBlur={() => void submit()}
                  spellCheck={false}
                  autoComplete="new-password"
                />
                <button type="button" className="canvas-eye" onClick={() => setShowKey((v) => !v)}>
                  {showKey ? Icons.eyeOff : Icons.eye}
                </button>
              </div>
              {channel.apiKeyLocked && (
                <div className="canvas-key-locked">{t("settings.canvas.apiKeyLockedNote")}</div>
              )}
            </div>
            <div className="canvas-field">
              <span className="canvas-field-label">
                {t("settings.canvas.fieldModel")}
                <em> · {t("settings.canvas.modelHint")}</em>
              </span>
              <div className="canvas-model-row" ref={modelRowRef}>
                <input
                  className="settings-input canvas-mono"
                  value={model}
                  onChange={(e) => setModel(e.target.value)}
                  onBlur={() => void submit()}
                  spellCheck={false}
                />
                <button
                  type="button"
                  className="canvas-model-fetch"
                  disabled={fetchingModels}
                  data-fetching={fetchingModels ? "1" : undefined}
                  onClick={() => void toggleModelList("image")}
                >
                  <i className="canvas-btn-spin" />
                  {fetchingModels ? t("settings.canvas.fetchingModels") : t("settings.canvas.fetchModels")}
                </button>
              </div>
              {modelPop === "image" &&
                modelAnchor &&
                fetchedModels.length > 0 &&
                createPortal(
                  <div
                    className="canvas-model-pop"
                    style={{ left: modelAnchor.left, top: modelAnchor.top, width: modelAnchor.width }}
                    onPointerDown={(e) => e.stopPropagation()}
                  >
                    {fetchedModels.map((m) => (
                      <button
                        key={m}
                        type="button"
                        className={`canvas-model-pop-item${m === model ? " is-current" : ""}`}
                        onClick={() => pickModel(m)}
                      >
                        {m}
                      </button>
                    ))}
                  </div>,
                  document.body,
                )}
            </div>
            <div className="canvas-field">
              <span className="canvas-field-label">
                {t("settings.canvas.fieldTextModel")}
                <em> · {t("settings.canvas.textModelHint")}</em>
              </span>
              <div className="canvas-model-row" ref={textModelRowRef}>
                <input
                  className="settings-input canvas-mono"
                  value={textModel}
                  onChange={(e) => setTextModel(e.target.value)}
                  onBlur={() => void submit()}
                  spellCheck={false}
                />
                <button
                  type="button"
                  className="canvas-model-fetch"
                  disabled={fetchingModels}
                  data-fetching={fetchingModels ? "1" : undefined}
                  onClick={() => void toggleModelList("text")}
                >
                  <i className="canvas-btn-spin" />
                  {fetchingModels ? t("settings.canvas.fetchingModels") : t("settings.canvas.fetchModels")}
                </button>
              </div>
              {modelPop === "text" &&
                modelAnchor &&
                fetchedModels.length > 0 &&
                createPortal(
                  <div
                    className="canvas-model-pop"
                    style={{ left: modelAnchor.left, top: modelAnchor.top, width: modelAnchor.width }}
                    onPointerDown={(e) => e.stopPropagation()}
                  >
                    {fetchedModels.map((m) => (
                      <button
                        key={m}
                        type="button"
                        className={`canvas-model-pop-item${m === textModel ? " is-current" : ""}`}
                        onClick={() => pickModel(m)}
                      >
                        {m}
                      </button>
                    ))}
                  </div>,
                  document.body,
                )}
            </div>
            <div className="canvas-field">
              <span className="canvas-field-label">
                {t("settings.canvas.fieldPrice")}
                <em> · {t("settings.canvas.priceHint")}</em>
              </span>
              <div className="canvas-price">
                <input
                  className="settings-input"
                  value={priceText}
                  inputMode="decimal"
                  onChange={(e) => setPriceText(e.target.value)}
                  onBlur={() => void submit()}
                />
                <IosSelect
                  className="canvas-currency"
                  value={currency}
                  options={[
                    { value: "$", label: "$" },
                    { value: "¥", label: "¥" },
                  ]}
                  onChange={(v) => {
                    setCurrency(v);
                    void submit();
                  }}
                />
              </div>
            </div>
          </div>
          {error && (
            <div className="ui-error" role="alert">{error}</div>
          )}
          <div className="canvas-form-actions">
            <button
              type="button"
              className="ui-btn"
              data-testing={testing ? "1" : undefined}
              onClick={onTest}
            >
              <i className="canvas-btn-spin" />
              {Icons.activity}
              <span>{testing ? t("settings.canvas.testing") : t("settings.canvas.test")}</span>
            </button>
            <button type="button" className="ui-btn-danger" onClick={onDelete}>
              {Icons.delete}
              {t("settings.canvas.deleteChannel")}
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

// ── 新建渠道表单（列表尾部展开） ──

export function ChannelCreateForm({ onCancel }: { onCancel: () => void }) {
  const { t } = useTranslation();
  const createAiChannel = useSettingsStore((s) => s.createAiChannel);
  const [name, setName] = useState("");
  const [protocol, setProtocol] = useState<"openai" | "gemini">("openai");
  const [baseUrl, setBaseUrl] = useState("");
  const [apiKey, setApiKey] = useState("");
  const [model, setModel] = useState("");
  const [textModel, setTextModel] = useState("");
  const [priceText, setPriceText] = useState("");
  const [currency, setCurrency] = useState("$");
  const [proxy, setProxy] = useState("");
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);

  const submit = async () => {
    setError("");
    if (baseUrl.trim() === "") {
      setError(t("settings.canvas.baseUrlRequired"));
      return;
    }
    if (apiKey.trim() === "") {
      setError(t("settings.canvas.apiKeyRequired"));
      return;
    }
    const price = priceText.trim() === "" ? null : Number.parseFloat(priceText);
    if (priceText.trim() !== "" && (!Number.isFinite(price) || (price as number) < 0)) {
      setError(t("settings.canvas.priceInvalid"));
      return;
    }
    const proxyTrimmed = proxy.trim();
    if (!isValidProxy(proxyTrimmed)) {
      setError(t("settings.canvas.proxyInvalid"));
      return;
    }
    setSaving(true);
    try {
      const input: AiChannelInput = {
        name,
        protocol,
        baseUrl,
        apiKey: apiKey.trim(),
        model,
        textModel,
        price,
        currency,
        proxy: proxyTrimmed,
      };
      await createAiChannel(input);
      onCancel();
    } catch (e) {
      setError(String(e));
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className="canvas-ch open">
      <div className="canvas-ch-body">
        <div className="canvas-form-grid">
          <div className="canvas-field">
            <span className="canvas-field-label">{t("settings.canvas.fieldName")}</span>
            <input className="settings-input" value={name} placeholder={t("settings.canvas.namePlaceholder")} onChange={(e) => setName(e.target.value)} />
          </div>
          <div className="canvas-field">
            <span className="canvas-field-label">{t("settings.canvas.fieldProtocol")}</span>
          <Segmented
            value={protocol}
            options={[
              { value: "openai", label: t("settings.canvas.protocolOpenai") },
              { value: "gemini", label: t("settings.canvas.protocolGemini") },
            ]}
            onChange={setProtocol}
            ariaLabel={t("settings.canvas.fieldProtocol")}
          />
          </div>
          <div className="canvas-field full">
            <span className="canvas-field-label">
              {t("settings.canvas.fieldBaseUrl")}
              <em> · {t("settings.canvas.baseUrlHint")}</em>
            </span>
            <input className="settings-input canvas-mono" value={baseUrl} onChange={(e) => setBaseUrl(e.target.value)} spellCheck={false} />
          </div>
          <div className="canvas-field full">
            <span className="canvas-field-label">
              {t("settings.canvas.fieldProxy")}
              <em> · {t("settings.canvas.proxyHint")}</em>
            </span>
            <input
              className="settings-input canvas-mono"
              value={proxy}
              placeholder={t("settings.canvas.proxyPlaceholder")}
              onChange={(e) => setProxy(e.target.value)}
              spellCheck={false}
            />
          </div>
          <div className="canvas-field full">
            <span className="canvas-field-label">{t("settings.canvas.fieldApiKey")}</span>
            <input
              className="settings-input canvas-mono"
              type="password"
              value={apiKey}
              onChange={(e) => setApiKey(e.target.value)}
              spellCheck={false}
              autoComplete="new-password"
            />
          </div>
          <div className="canvas-field">
            <span className="canvas-field-label">
              {t("settings.canvas.fieldModel")}
              <em> · {t("settings.canvas.modelHint")}</em>
            </span>
            <input className="settings-input canvas-mono" value={model} onChange={(e) => setModel(e.target.value)} spellCheck={false} />
          </div>
          <div className="canvas-field">
            <span className="canvas-field-label">
              {t("settings.canvas.fieldTextModel")}
              <em> · {t("settings.canvas.textModelHint")}</em>
            </span>
            <input className="settings-input canvas-mono" value={textModel} onChange={(e) => setTextModel(e.target.value)} spellCheck={false} />
          </div>
          <div className="canvas-field">
            <span className="canvas-field-label">
              {t("settings.canvas.fieldPrice")}
              <em> · {t("settings.canvas.priceHint")}</em>
            </span>
            <div className="canvas-price">
              <input className="settings-input" value={priceText} inputMode="decimal" onChange={(e) => setPriceText(e.target.value)} />
              <IosSelect
                className="canvas-currency"
                value={currency}
                options={[
                  { value: "$", label: "$" },
                  { value: "¥", label: "¥" },
                ]}
                onChange={setCurrency}
              />
            </div>
          </div>
        </div>
        {error && <div className="ui-error" role="alert">{error}</div>}
        <div className="canvas-form-actions">
          <button type="button" className="ui-btn" onClick={onCancel}>
            {t("common.cancel")}
          </button>
          <button type="button" className="ui-btn-primary" disabled={saving} onClick={() => void submit()}>
            {t("common.save")}
          </button>
        </div>
      </div>
    </div>
  );
}
