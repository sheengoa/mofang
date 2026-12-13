// 画布设置页（画布设置独立成页）：生成服务渠道（多组 Base URL + Key，
// 拖拽排序 + 互斥手风琴编辑）→ 自动调度（手动/延迟/价格/综合四策略 +
// 价格权重滑杆）→ 故障处理（失败切换 / 鉴权自动停用 / 限流冷却）→
// 生成默认值（默认模型 / 单次并发 / 请求超时）。全部自持久化：改动即
// 落库，不走设置页统一保存按钮（与原 AI 生图分区同惯例）。
// Key 不回传前端：列表只有掩码，编辑表单 Key 留空 = 保留原值。
// 渠道行与新建表单在 CanvasChannelEditor.tsx，冷却心跳在 useCooldownNow.ts。
import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  DndContext,
  closestCenter,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import {
  SortableContext,
  arrayMove,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { useShallow } from "zustand/react/shallow";
import { isValidProxy } from "../../../utils/proxyUrl";
import { useSettingsStore, type AiChannel, type AiStrategy } from "../../../stores/settingsStore";
import { ConfirmDialog } from "../../../components/ConfirmDialog";
import { Icons } from "../../../components/Icons";
import { IosSelect, Toggle } from "../../../components/ui";
import { ChannelCreateForm, ChannelRow } from "./CanvasChannelEditor";
import { useCooldownNow } from "./useCooldownNow";

// ── 生效渠道预览：按当前策略与渠道数据本地演算下次生成会用谁 ──

function RoutePreview() {
  const { t } = useTranslation();
  // 精确订阅：只挑演算要用的字段，仓库其他设置变化不触发本组件重渲染。
  const { aiChannels: channels, aiStrategy, aiBalancePriceWeight, aiManualChannelId } = useSettingsStore(
    useShallow((s) => ({
      aiChannels: s.aiChannels,
      aiStrategy: s.aiStrategy,
      aiBalancePriceWeight: s.aiBalancePriceWeight,
      aiManualChannelId: s.aiManualChannelId,
    })),
  );
  // 冷却倒计时心跳：有启用渠道持有冷却截止值时每秒走针，到期自动刷新
  // 预览（纯数据取最大截止值，渲染期不读时钟）。
  const maxCooldown = Math.max(0, ...channels.filter((c) => c.enabled).map((c) => c.cooldownUntilMs));
  const nowMs = useCooldownNow(maxCooldown);
  const pick = useMemo<AiChannel | null>(() => {
    // 与后端调度同判（scheduling.rs ordered_channel_targets）：启用 +
    // 非自动停用 + 不在限流冷却期；冷却到期经下方 tick 自动刷新预览。
    const usable = channels.filter(
      (c) => c.enabled && c.status !== "auto_disabled" && c.cooldownUntilMs <= nowMs,
    );
    const candidates = usable.length > 0 ? usable : [];
    if (candidates.length === 0) return null;
    switch (aiStrategy) {
      case "manual":
        return candidates.find((c) => c.id === aiManualChannelId) ?? null;
      case "latency": {
        const withLatency = candidates.filter((c) => c.lastLatencyMs != null);
        if (withLatency.length === 0) return candidates[0];
        return withLatency.reduce((a, b) => ((b.lastLatencyMs as number) < (a.lastLatencyMs as number) ? b : a));
      }
      case "price": {
        const withPrice = candidates.filter((c) => c.price != null);
        if (withPrice.length === 0) return candidates[0];
        return withPrice.reduce((a, b) => {
          const pa = (a.price as number) * (a.currency === "¥" ? 1 / 7.2 : 1);
          const pb = (b.price as number) * (b.currency === "¥" ? 1 / 7.2 : 1);
          if (pb !== pa) return pb < pa ? b : a;
          return ((b.lastLatencyMs ?? Infinity) < (a.lastLatencyMs ?? Infinity) ? b : a);
        });
      }
      case "balance": {
        const scored = candidates.map((c) => ({
          c,
          price: c.price == null ? null : c.price * (c.currency === "¥" ? 1 / 7.2 : 1),
        }));
        const prices = scored.map((s) => s.price).filter((p): p is number => p != null);
        const lats = candidates.map((c) => c.lastLatencyMs).filter((l): l is number => l != null);
        const pMin = Math.min(...(prices.length > 0 ? prices : [0]));
        const pMax = Math.max(...(prices.length > 0 ? prices : [1]));
        const lMin = Math.min(...(lats.length > 0 ? lats : [0]));
        const lMax = Math.max(...(lats.length > 0 ? lats : [1]));
        const norm = (v: number, min: number, max: number) =>
          max > min ? (v - min) / (max - min) : 0.5;
        const w = aiBalancePriceWeight / 100;
        return scored
          .map(({ c, price }) => {
            const priceScore = price == null ? 1 : norm(price, pMin, pMax);
            const latScore = c.lastLatencyMs == null ? 1 : norm(c.lastLatencyMs, lMin, lMax);
            return { c, score: priceScore * w + latScore * (1 - w) };
          })
          .reduce((a, b) => (b.score < a.score ? b : a)).c;
      }
    }
  }, [channels, aiStrategy, aiBalancePriceWeight, aiManualChannelId, nowMs]);

  const desc = (c: AiChannel): string => {
    const parts: string[] = [];
    if (c.price != null) parts.push(`${c.currency}${c.price}/${t("settings.canvas.perImage")}`);
    if (c.lastLatencyMs != null) parts.push(`${c.lastLatencyMs} ms`);
    return parts.length > 0 ? ` · ${parts.join(" · ")}` : "";
  };

  return (
    <div className="canvas-route">
      {Icons.route}
      {pick ? (
        <span>
          {t("settings.canvas.routePrefix")}
          <b>{pick.name}</b>
          <span>{desc(pick)}</span>
        </span>
      ) : (
        <span>{t("settings.canvas.routeEmpty")}</span>
      )}
    </div>
  );
}

// ── 页面主体 ──

export function CanvasSettings() {
  const { t } = useTranslation();
  // 精确订阅：逐字段挑本页实际用到的数据与动作，仓库其他设置变化
  //（如剪切板、径向菜单）不再触发整页重渲染。
  const settings = useSettingsStore(
    useShallow((s) => ({
      aiChannels: s.aiChannels,
      aiStrategy: s.aiStrategy,
      aiBalancePriceWeight: s.aiBalancePriceWeight,
      aiFailover: s.aiFailover,
      aiAutoDisableAuth: s.aiAutoDisableAuth,
      aiRateLimitCooldown: s.aiRateLimitCooldown,
      aiConcurrency: s.aiConcurrency,
      aiManualChannelId: s.aiManualChannelId,
      aiModel: s.aiModel,
      aiTextModel: s.aiTextModel,
      aiProxy: s.aiProxy,
      aiTimeout: s.aiTimeout,
      saveAiScheduling: s.saveAiScheduling,
      testAiChannel: s.testAiChannel,
      loadAiChannels: s.loadAiChannels,
      reorderAiChannels: s.reorderAiChannels,
      setAiChannelEnabled: s.setAiChannelEnabled,
      restoreAiChannel: s.restoreAiChannel,
      deleteAiChannel: s.deleteAiChannel,
      saveAiSettings: s.saveAiSettings,
    })),
  );
  const {
    aiChannels: channels,
    aiStrategy,
    aiBalancePriceWeight,
    aiFailover,
    aiAutoDisableAuth,
    aiRateLimitCooldown,
    aiConcurrency,
    aiManualChannelId,
    aiModel,
    aiTextModel,
    aiProxy,
    aiTimeout,
  } = settings;
  // 互斥手风琴：同一时间只展开一条渠道（null = 全部收起；"__new__" = 新建表单）。
  const [expanded, setExpanded] = useState<string | null>(null);
  // 测速进行中的渠道集合与「全部测速」进度（null = 空闲）。
  const [testingIds, setTestingIds] = useState<Set<string>>(new Set());
  const [testAllProgress, setTestAllProgress] = useState<{ done: number; total: number } | null>(null);
  // 权重滑杆拖动中的草稿值（null = 空闲）：拖动只更新本地预览，
  // 松手/松键/失焦才落库，避免拖一次写几十条设置。
  const [weightDraft, setWeightDraft] = useState<number | null>(null);
  // 待删除确认的渠道（删除会连带 Key，走应用内确认对话框）。
  const [pendingDelete, setPendingDelete] = useState<AiChannel | null>(null);

  const commitWeight = async () => {
    if (weightDraft == null) return;
    const value = weightDraft;
    setWeightDraft(null);
    await settings.saveAiScheduling({ aiBalancePriceWeight: value });
  };

  const runTest = async (id: string) => {
    if (testingIds.has(id)) return;
    setTestingIds((prev) => new Set(prev).add(id));
    try {
      await settings.testAiChannel(id);
    } catch (e) {
      console.error("Channel speed test failed:", e);
    } finally {
      setTestingIds((prev) => {
        const next = new Set(prev);
        next.delete(id);
        return next;
      });
    }
  };

  // 全部测速：并发 2 逐条跑完启用渠道，按钮显示进度。
  const runTestAll = async () => {
    if (testAllProgress) return;
    const targets = channels.filter((c) => c.enabled);
    if (targets.length === 0) return;
    const total = targets.length;
    setTestAllProgress({ done: 0, total });
    let done = 0;
    const queue = [...targets];
    const worker = async () => {
      while (queue.length > 0) {
        const channel = queue.shift();
        if (!channel) break;
        await runTest(channel.id);
        done += 1;
        setTestAllProgress({ done, total });
      }
    };
    await Promise.all([worker(), worker()]);
    setTestAllProgress(null);
  };

  useEffect(() => {
    void settings.loadAiChannels();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 5 } }),
  );

  const onDragEnd = (event: DragEndEvent) => {
    const { active, over } = event;
    if (!over || active.id === over.id) return;
    const oldIndex = channels.findIndex((c) => c.id === active.id);
    const newIndex = channels.findIndex((c) => c.id === over.id);
    if (oldIndex < 0 || newIndex < 0) return;
    void settings.reorderAiChannels(arrayMove(channels.map((c) => c.id), oldIndex, newIndex));
  };

  // 本地数值输入（并发/冷却/超时）：失焦钳制提交，与既有 AI 设置同惯例。
  // 文本状态跟随 store 装载同步：设置可能在组件挂载后才异步就绪，不同步
  // 会把装载到的真实值在下次失焦时覆盖回默认值。
  const [cooldownText, setCooldownText] = useState(String(aiRateLimitCooldown));
  const [concurrencyText, setConcurrencyText] = useState(String(aiConcurrency));
  const [timeoutText, setTimeoutText] = useState(String(aiTimeout));
  const [modelText, setModelText] = useState(aiModel);
  const [textModelText, setTextModelText] = useState(aiTextModel);
  const [proxyText, setProxyText] = useState(aiProxy);
  // 全局默认代理的行内校验错误（ui-error 显示，不弹对话框）。
  const [proxyError, setProxyError] = useState(false);
  useEffect(() => setCooldownText(String(aiRateLimitCooldown)), [aiRateLimitCooldown]);
  useEffect(() => setConcurrencyText(String(aiConcurrency)), [aiConcurrency]);
  useEffect(() => setTimeoutText(String(aiTimeout)), [aiTimeout]);
  useEffect(() => setModelText(aiModel), [aiModel]);
  useEffect(() => setTextModelText(aiTextModel), [aiTextModel]);
  useEffect(() => setProxyText(aiProxy), [aiProxy]);

  /** 全局默认代理失焦提交：非法不落库（红边提示，词保留可改）。 */
  const submitGlobalProxy = () => {
    const value = proxyText.trim();
    if (!isValidProxy(value)) {
      setProxyError(true);
      return;
    }
    setProxyError(false);
    setProxyText(value);
    void settings.saveAiSettings({ aiProxy: value });
  };

  const enabledChannels = channels.filter((c) => c.enabled);

  return (
    <div className="canvas-settings">
      {/* ── 1. 生成服务渠道 ── */}
      <div className="canvas-sec">
        <div className="canvas-sec-title">
          <span>{t("settings.canvas.channelsTitle")}</span>
          <button
            type="button"
            className="ui-btn"
            data-testing={testAllProgress ? "1" : undefined}
            disabled={channels.filter((c) => c.enabled).length === 0}
            onClick={() => void runTestAll()}
          >
            <i className="canvas-btn-spin" />
            {Icons.activity}
            <span>
              {testAllProgress
                ? t("settings.canvas.testAllProgress", { done: testAllProgress.done, total: testAllProgress.total })
                : t("settings.canvas.testAll")}
            </span>
          </button>
        </div>
        <p className="ui-sub">{t("settings.canvas.channelsNote")}</p>
        <div className="settings-card canvas-channel-card">
          {channels.length > 0 ? (
            <DndContext
              sensors={sensors}
              collisionDetection={closestCenter}
              onDragEnd={onDragEnd}
            >
              <SortableContext items={channels.map((c) => c.id)} strategy={verticalListSortingStrategy}>
                {channels.map((channel) => (
                  <ChannelRow
                    key={channel.id}
                    channel={channel}
                    open={expanded === channel.id}
                    testing={testingIds.has(channel.id)}
                    onToggle={() => setExpanded(expanded === channel.id ? null : channel.id)}
                    onEnabledChange={(enabled) => void settings.setAiChannelEnabled(channel.id, enabled)}
                    onDelete={() => setPendingDelete(channel)}
                    onTest={() => void runTest(channel.id)}
                    onRestore={() => void settings.restoreAiChannel(channel.id)}
                  />
                ))}
              </SortableContext>
            </DndContext>
          ) : (
            <div className="canvas-ch-empty">{t("settings.canvas.emptyHint")}</div>
          )}
          {expanded === "__new__" ? (
            <ChannelCreateForm onCancel={() => setExpanded(null)} />
          ) : (
            <button type="button" className="canvas-ch-add" onClick={() => setExpanded("__new__")}>
              {Icons.add}
              {t("settings.canvas.addChannel")}
            </button>
          )}
        </div>
      </div>

      {/* 删除渠道确认：连带 Base URL 与 Key 且不可撤销 */}
      {pendingDelete && (
        <ConfirmDialog
          message={t("settings.canvas.deleteConfirm", { name: pendingDelete.name })}
          hint={t("settings.canvas.deleteConfirmHint")}
          onCancel={() => setPendingDelete(null)}
          onConfirm={() => {
            if (expanded === pendingDelete.id) setExpanded(null);
            // Promise 交还给确认框兜底：在回调里 void 掉的话，删除失败会
            // 变成未处理拒绝（渠道仍留在列表里即失败的可见结果）。
            return settings.deleteAiChannel(pendingDelete.id);
          }}
        />
      )}

      {/* ── 2. 自动调度 ── */}
      <div className="canvas-sec">
        <div className="canvas-sec-title"><span>{t("settings.canvas.strategyTitle")}</span></div>
        <p className="ui-sub">{t("settings.canvas.strategyNote")}</p>
        <div className="settings-card">
          {(
            [
              ["manual", t("settings.canvas.strategyManual"), t("settings.canvas.strategyManualDesc")],
              ["latency", t("settings.canvas.strategyLatency"), t("settings.canvas.strategyLatencyDesc")],
              ["price", t("settings.canvas.strategyPrice"), t("settings.canvas.strategyPriceDesc")],
              ["balance", t("settings.canvas.strategyBalance"), t("settings.canvas.strategyBalanceDesc")],
            ] as [AiStrategy, string, string][]
          ).map(([key, label, desc]) => (
            <button
              key={key}
              type="button"
              className={`canvas-strategy${aiStrategy === key ? " on" : ""}`}
              onClick={() => void settings.saveAiScheduling({ aiStrategy: key })}
            >
              <span className="canvas-radio" />
              <span className="canvas-st-main">
                <span className="canvas-st-name">{label}</span>
                <span className="canvas-st-desc ui-sub">{desc}</span>
              </span>
            </button>
          ))}
          {aiStrategy === "manual" && (
            <div className="canvas-st-extra">
              <IosSelect
                className="canvas-st-select"
                value={aiManualChannelId}
                disabled={enabledChannels.length === 0}
                placeholder={t("settings.canvas.noEnabledChannels")}
                options={enabledChannels.map((c) => ({
                  value: c.id,
                  label:
                    c.name +
                    (c.price != null ? `（${c.currency}${c.price}/${t("settings.canvas.perImage")}` : "") +
                    (c.lastLatencyMs != null ? ` · ${c.lastLatencyMs} ms）` : c.price != null ? "）" : ""),
                }))}
                onChange={(v) => void settings.saveAiScheduling({ aiManualChannelId: v })}
              />
            </div>
          )}
          {aiStrategy === "balance" && (
            <div className="canvas-st-extra">
              <div className="canvas-slider-row">
                <span className="canvas-slider-cap">{t("settings.canvas.preferPrice")}</span>
                <div className="canvas-slider-mid">
                  <input
                    type="range"
                    className="ui-slider"
                    min={0}
                    max={100}
                    value={weightDraft ?? aiBalancePriceWeight}
                    onChange={(e) => setWeightDraft(Number(e.target.value))}
                    onPointerUp={() => void commitWeight()}
                    onKeyUp={() => void commitWeight()}
                    onBlur={() => void commitWeight()}
                  />
                </div>
                <span className="canvas-slider-cap">{t("settings.canvas.preferLatency")}</span>
                <span className="canvas-slider-val">
                  {t("settings.canvas.weightPrice", { p: weightDraft ?? aiBalancePriceWeight, l: 100 - (weightDraft ?? aiBalancePriceWeight) })}
                </span>
              </div>
            </div>
          )}
          <RoutePreview />
        </div>
      </div>

      {/* ── 3. 故障处理 ── */}
      <div className="canvas-sec">
        <div className="canvas-sec-title"><span>{t("settings.canvas.faultTitle")}</span></div>
        <div className="settings-card">
          <div className="canvas-row">
            <div className="canvas-row-main">
              <div className="canvas-row-label">{t("settings.canvas.failover")}</div>
              <div className="ui-sub">{t("settings.canvas.failoverHint")}</div>
            </div>
            <Toggle
              checked={aiFailover}
              onChange={(next) => void settings.saveAiScheduling({ aiFailover: next })}
              ariaLabel={t("settings.canvas.failover")}
            />
          </div>
          <div className="canvas-row">
            <div className="canvas-row-main">
              <div className="canvas-row-label">{t("settings.canvas.autoDisable")}</div>
              <div className="ui-sub">{t("settings.canvas.autoDisableHint")}</div>
            </div>
            <Toggle
              checked={aiAutoDisableAuth}
              onChange={(next) => void settings.saveAiScheduling({ aiAutoDisableAuth: next })}
              ariaLabel={t("settings.canvas.autoDisable")}
            />
          </div>
          <div className="canvas-row">
            <div className="canvas-row-main">
              <div className="canvas-row-label">{t("settings.canvas.cooldown")}</div>
              <div className="ui-sub">{t("settings.canvas.cooldownHint")}</div>
            </div>
            <input
              className="settings-input canvas-w-md"
              value={cooldownText}
              inputMode="numeric"
              onChange={(e) => setCooldownText(e.target.value)}
              onBlur={() => {
                const n = Number.parseInt(cooldownText, 10);
                const secs = Number.isFinite(n) ? Math.min(3600, Math.max(5, n)) : 300;
                setCooldownText(String(secs));
                void settings.saveAiScheduling({ aiRateLimitCooldown: secs });
              }}
            />
            <span className="canvas-suffix">{t("settings.canvas.seconds")}</span>
          </div>
        </div>
      </div>

      {/* ── 4. 生成默认值 ── */}
      <div className="canvas-sec">
        <div className="canvas-sec-title"><span>{t("settings.canvas.defaultsTitle")}</span></div>
        <p className="ui-sub">{t("settings.canvas.defaultsNote")}</p>
        <div className="settings-card">
          <div className="canvas-row">
            <div className="canvas-row-main"><div className="canvas-row-label">{t("settings.canvas.defaultModel")}</div></div>
            <input
              className="settings-input canvas-mono canvas-w-lg"
              value={modelText}
              placeholder={t("settings.canvas.modelPlaceholder")}
              onChange={(e) => setModelText(e.target.value)}
              onBlur={() => void settings.saveAiSettings({ aiModel: modelText.trim() })}
              spellCheck={false}
            />
          </div>
          <div className="canvas-row">
            <div className="canvas-row-main">
              <div className="canvas-row-label">{t("settings.canvas.defaultTextModel")}</div>
              <div className="ui-sub">{t("settings.canvas.defaultTextModelHint")}</div>
            </div>
            <input
              className="settings-input canvas-mono canvas-w-lg"
              value={textModelText}
              placeholder={t("settings.canvas.modelPlaceholder")}
              onChange={(e) => setTextModelText(e.target.value)}
              onBlur={() => void settings.saveAiSettings({ aiTextModel: textModelText.trim() })}
              spellCheck={false}
            />
          </div>
          <div className="canvas-row">
            <div className="canvas-row-main">
              <div className="canvas-row-label">{t("settings.canvas.defaultProxy")}</div>
              <div className="ui-sub">{t("settings.canvas.defaultProxyHint")}</div>
            </div>
            <input
              className={`settings-input canvas-mono canvas-w-lg${proxyError ? " is-error" : ""}`}
              value={proxyText}
              placeholder={t("settings.canvas.proxyPlaceholder")}
              onChange={(e) => {
                setProxyText(e.target.value);
                if (proxyError) setProxyError(false);
              }}
              onBlur={submitGlobalProxy}
              spellCheck={false}
            />
          </div>
          {proxyError && (
            <div className="ui-error" role="alert">{t("settings.canvas.proxyInvalid")}</div>
          )}
          <div className="canvas-row">
            <div className="canvas-row-main">
              <div className="canvas-row-label">{t("settings.canvas.concurrency")}</div>
              <div className="ui-sub">{t("settings.canvas.concurrencyHint")}</div>
            </div>
            <input
              className="settings-input canvas-w-sm"
              value={concurrencyText}
              inputMode="numeric"
              onChange={(e) => setConcurrencyText(e.target.value)}
              onBlur={() => {
                const n = Number.parseInt(concurrencyText, 10);
                const v = Number.isFinite(n) ? Math.min(8, Math.max(1, n)) : 4;
                setConcurrencyText(String(v));
                void settings.saveAiScheduling({ aiConcurrency: v });
              }}
            />
          </div>
          <div className="canvas-row">
            <div className="canvas-row-main"><div className="canvas-row-label">{t("settings.canvas.timeout")}</div></div>
            <input
              className="settings-input canvas-w-md"
              value={timeoutText}
              inputMode="numeric"
              onChange={(e) => setTimeoutText(e.target.value)}
              onBlur={() => {
                const n = Number.parseInt(timeoutText, 10);
                const v = Number.isFinite(n) ? Math.min(600, Math.max(5, n)) : 300;
                setTimeoutText(String(v));
                void settings.saveAiSettings({ aiTimeout: v });
              }}
            />
            <span className="canvas-suffix">{t("settings.canvas.seconds")}</span>
          </div>
        </div>
      </div>
    </div>
  );
}
