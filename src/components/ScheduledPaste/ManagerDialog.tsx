// 定时粘贴任务管理对话框：portal + 全局 dialog-overlay/content（共享样式
// 零私有浮层基建），Esc 收口 useEscapeKey。列表序 = 后端 list 序（待发按
// 时间升序在前，历史按时间降序在后）。行动作：待发 → 取消（ConfirmDialog
// 走规则 26 一句问 + *ConfirmHint）；错过/失败 → 重新定时（同一内容快照
// 建新任务，预设 chip 与径向面板同款）+ 删除记录；终态 → 删除记录。
// invoke 全部经 scheduledPasteStore（UI 层禁直连）。
import { useEffect, useState } from "react";
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { ConfirmDialog } from "../ConfirmDialog";
import { useEscapeKey } from "../../hooks/useEscapeKey";
import {
  useScheduledPasteStore,
  type ScheduleCreateInput,
  type ScheduledPasteStatus,
  type ScheduledPasteTask,
} from "../../stores/scheduledPasteStore";
import { formatTime } from "../../utils/formatTime";

/** 状态 → 徽标文案键（字面量表，供 i18n 守卫静态检查）。 */
const STATUS_LABEL_KEYS: Record<ScheduledPasteStatus, string> = {
  pending: "scheduledPaste.statusPending",
  done: "scheduledPaste.statusDone",
  failed: "scheduledPaste.statusFailed",
  missed: "scheduledPaste.statusMissed",
  cancelled: "scheduledPaste.statusCancelled",
};

const STATUS_CLASS_NAMES: Record<ScheduledPasteStatus, string> = {
  pending: "is-pending",
  done: "is-done",
  failed: "is-failed",
  missed: "is-missed",
  cancelled: "is-cancelled",
};

const RESCHEDULE_PRESETS: Array<{ minutes: number; labelKey: string }> = [
  { minutes: 5, labelKey: "scheduledPaste.preset5m" },
  { minutes: 30, labelKey: "scheduledPaste.preset30m" },
  { minutes: 60, labelKey: "scheduledPaste.preset60m" },
  { minutes: 1440, labelKey: "scheduledPaste.presetTomorrow" },
];

function formatFireTime(fireAtMs: number): string {
  return formatTime(new Date(fireAtMs).toISOString());
}

export default function ScheduledPasteManagerDialog({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  const { tasks, loading, loadTasks, cancelTask, deleteTask, createTask } =
    useScheduledPasteStore();
  const [confirmTarget, setConfirmTarget] = useState<ScheduledPasteTask | null>(null);
  const [rescheduleId, setRescheduleId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEscapeKey(onClose);
  useEffect(() => {
    void loadTasks();
  }, [loadTasks]);

  const pendingCount = tasks.filter((task) => task.status === "pending").length;

  const handleReschedule = async (task: ScheduledPasteTask, fireAtMs: number) => {
    setError(null);
    try {
      await createTask({
        payloadKind: task.payload_kind as ScheduleCreateInput["payloadKind"],
        payloadJson: task.payload_json,
        label: task.label,
        fireAtMs,
        sendEnter: task.send_enter,
      });
      setRescheduleId(null);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  };

  return createPortal(
    <div className="dialog-overlay" onClick={onClose}>
      <div
        className="dialog-content scheduled-paste-dialog"
        onClick={(event) => event.stopPropagation()}
      >
        <h3 className="dialog-title">{t("scheduledPaste.managerTitle")}</h3>
        {pendingCount > 0 && (
          <div className="scheduled-paste-count" data-scheduled-pending-count={pendingCount}>
            {t("scheduledPaste.pendingCount", { count: pendingCount })}
          </div>
        )}
        <div className="scheduled-paste-list">
          {tasks.length === 0 ? (
            <div className="scheduled-paste-empty">
              {loading ? t("common.loading") : t("scheduledPaste.empty")}
            </div>
          ) : (
            tasks.map((task) => (
              <div key={task.id} className="scheduled-paste-row" data-scheduled-row={task.id}>
                <div className="scheduled-paste-row-main">
                  <span className={`scheduled-paste-status ${STATUS_CLASS_NAMES[task.status]}`}>
                    {t(STATUS_LABEL_KEYS[task.status])}
                  </span>
                  <div className="scheduled-paste-row-text">
                    <span className="scheduled-paste-label" title={task.label}>
                      {task.label}
                    </span>
                    <span className="scheduled-paste-time">
                      {task.status === "pending"
                        ? `${t("scheduledPaste.fireAtLabel")} ${formatFireTime(task.fire_at_ms)}`
                        : task.fired_at
                          ? `${t("scheduledPaste.firedAtLabel")} ${formatFireTime(Date.parse(task.fired_at))}`
                          : formatFireTime(task.fire_at_ms)}
                    </span>
                  </div>
                  {task.send_enter && (
                    <span className="scheduled-paste-send-badge">
                      {t("scheduledPaste.sendBadge")}
                    </span>
                  )}
                </div>
                <div className="scheduled-paste-row-actions">
                  {task.status === "pending" && (
                    <button
                      type="button"
                      className="ui-card-btn ui-card-btn-sm"
                      onClick={() => setConfirmTarget(task)}
                    >
                      {t("scheduledPaste.cancelTask")}
                    </button>
                  )}
                  {(task.status === "missed" || task.status === "failed") && (
                    <button
                      type="button"
                      className="ui-card-btn ui-card-btn-sm"
                      onClick={() =>
                        setRescheduleId((current) => (current === task.id ? null : task.id))
                      }
                    >
                      {t("scheduledPaste.reschedule")}
                    </button>
                  )}
                  {task.status !== "pending" && (
                    <button
                      type="button"
                      className="ui-card-btn ui-card-btn-sm ui-card-btn-danger"
                      onClick={() => void deleteTask(task.id).catch((e) => {
                        setError(e instanceof Error ? e.message : String(e));
                      })}
                    >
                      {t("scheduledPaste.deleteTask")}
                    </button>
                  )}
                </div>
                {rescheduleId === task.id && (
                  <div className="scheduled-paste-reschedule">
                    {RESCHEDULE_PRESETS.map((preset) => (
                      <button
                        key={preset.minutes}
                        type="button"
                        className="ui-card-btn ui-card-btn-sm"
                        onClick={() => void handleReschedule(task, Date.now() + preset.minutes * 60_000)}
                      >
                        {t(preset.labelKey)}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            ))
          )}
        </div>
        {error && <div className="scheduled-paste-error">{error}</div>}
        <div className="dialog-actions">
          <button type="button" className="dialog-btn secondary" onClick={onClose}>
            {t("common.close")}
          </button>
        </div>
      </div>
      {confirmTarget && (
        <ConfirmDialog
          message={t("scheduledPaste.cancelConfirm")}
          hint={t("scheduledPaste.cancelConfirmHint")}
          onConfirm={async () => {
            if (!confirmTarget) return;
            try {
              await cancelTask(confirmTarget.id);
            } catch (e) {
              setError(e instanceof Error ? e.message : String(e));
            }
          }}
          onCancel={() => setConfirmTarget(null)}
        />
      )}
    </div>,
    document.body,
  );
}
