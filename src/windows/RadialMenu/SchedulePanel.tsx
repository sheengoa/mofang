// 定时粘贴小面板：portal 到 body 的固定定位面板（复刻分组下拉模式——
// 锚点定位 + 视口收拢；面板在 body 层，点它不触发菜单空白收起）。
// 预设一键即建；自定义时:分经 IosSelect（in-page 下拉，不用
// datetime-local——WebKitGTK 原生弹层会抢走窗口焦点）；回车发送经
// Toggle，默认关（误贴风险面，用户显式开启）。
// 定位由 useRadialSchedule 计算锚点矩形，本组件只做视口内收拢。
import { useMemo, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import IosSelect from "../../components/ui/IosSelect";
import { Toggle } from "../../components/ui/Toggle";
import { Icons } from "../../components/Icons";
import { computeCustomFireAt, type SchedulePanelProps } from "./useRadialSchedule";

const PANEL_WIDTH = 248;
const PANEL_HEIGHT_ESTIMATE = 232;

function pad2(value: number): string {
  return value.toString().padStart(2, "0");
}

export default function SchedulePanel({
  anchorRect,
  item,
  openedAtMs,
  error,
  onClose,
  onCreate,
}: SchedulePanelProps) {
  const { t } = useTranslation();
  const [sendEnter, setSendEnter] = useState(false);
  const [creating, setCreating] = useState(false);
  const defaultHour = useMemo(() => (new Date(openedAtMs).getHours() + 1) % 24, [openedAtMs]);
  const [hour, setHour] = useState(defaultHour);
  const [minute, setMinute] = useState(0);

  const style = useMemo(() => {
    let left = anchorRect.left + anchorRect.width - PANEL_WIDTH;
    left = Math.max(8, Math.min(left, window.innerWidth - PANEL_WIDTH - 8));
    let top = anchorRect.top + anchorRect.height + 6;
    if (top + PANEL_HEIGHT_ESTIMATE > window.innerHeight - 8) {
      top = Math.max(8, anchorRect.top - PANEL_HEIGHT_ESTIMATE - 6);
    }
    return { left, top };
  }, [anchorRect]);

  const hourOptions = useMemo(
    () => Array.from({ length: 24 }, (_, value) => ({ value: String(value), label: pad2(value) })),
    [],
  );
  const minuteOptions = useMemo(
    () =>
      Array.from({ length: 12 }, (_, index) => {
        const value = index * 5;
        return { value: String(value), label: pad2(value) };
      }),
    [],
  );

  const custom = computeCustomFireAt(openedAtMs, hour, minute);
  const customTimeLabel = `${pad2(hour)}:${pad2(minute)}`;

  const runCreate = async (fireAtMs: number) => {
    if (creating) return;
    setCreating(true);
    try {
      await onCreate(fireAtMs, sendEnter);
    } finally {
      setCreating(false);
    }
  };

  const presets: Array<{ minutes: number; label: string }> = [
    { minutes: 1, label: t("scheduledPaste.preset1m") },
    { minutes: 5, label: t("scheduledPaste.preset5m") },
    { minutes: 30, label: t("scheduledPaste.preset30m") },
    { minutes: 60, label: t("scheduledPaste.preset60m") },
    { minutes: 1440, label: t("scheduledPaste.presetTomorrow") },
  ];

  return createPortal(
    <div
      className="radial-schedule-panel"
      data-radial-schedule-panel
      role="dialog"
      aria-label={t("scheduledPaste.panelTitle")}
      style={{ left: style.left, top: style.top }}
      onClick={(event) => event.stopPropagation()}
      onMouseDown={(event) => event.stopPropagation()}
    >
      <div className="radial-schedule-title">
        {Icons.clock}
        <span>{t("scheduledPaste.panelTitle")}</span>
        <button
          type="button"
          className="radial-schedule-close"
          aria-label={t("common.cancel")}
          onClick={onClose}
        >
          {Icons.close}
        </button>
      </div>
      <div className="radial-schedule-content" title={item.content}>
        {item.title || item.content}
      </div>
      <label className="radial-schedule-send">
        <span>{t("scheduledPaste.sendToggle")}</span>
        <Toggle checked={sendEnter} onChange={setSendEnter} ariaLabel={t("scheduledPaste.sendToggle")} />
      </label>
      <div className="radial-schedule-presets">
        {presets.map((preset) => (
          <button
            key={preset.minutes}
            type="button"
            className="radial-schedule-preset"
            data-schedule-preset={preset.minutes}
            disabled={creating}
            onClick={() => void runCreate(Date.now() + preset.minutes * 60_000)}
          >
            {preset.label}
          </button>
        ))}
      </div>
      <div className="radial-schedule-custom">
        <span className="radial-schedule-custom-label">
          {t("scheduledPaste.customLabel")}
        </span>
        <div className="radial-schedule-custom-selects">
          <IosSelect
            className="radial-schedule-select"
            value={String(hour)}
            options={hourOptions}
            onChange={(value) => setHour(Number(value))}
          />
          <span className="radial-schedule-colon">:</span>
          <IosSelect
            className="radial-schedule-select"
            value={String(minute)}
            options={minuteOptions}
            onChange={(value) => setMinute(Number(value))}
          />
        </div>
        <button
          type="button"
          className="radial-schedule-confirm"
          disabled={creating}
          onClick={() => void runCreate(custom.fireAtMs)}
        >
          {custom.tomorrow
            ? t("scheduledPaste.customAt", {
                day: t("scheduledPaste.dayTomorrow"),
                time: customTimeLabel,
              })
            : t("scheduledPaste.customAt", {
                day: t("scheduledPaste.dayToday"),
                time: customTimeLabel,
              })}
        </button>
      </div>
      {error && <div className="radial-schedule-error">{error}</div>}
    </div>,
    document.body,
  );
}
