// 采集进度 toast：扩展/手动提交的采集任务经 collect-task-progress 事件
// 推送到主窗右下角（api-toast 家族第四层堆叠）。进行中显示阶段文案
// （下载中/合流中/入库中）+ 细进度条（total 未知时不确定态）；成功 4s
// 自动消失，失败驻留提供「重试」（同 URL/文件名/分组再投一单）。事件
// 即全量任务快照，按 taskId upsert。
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { Icons } from "./Icons";

interface CollectProgress {
  taskId: string;
  url: string;
  filename: string;
  group: string;
  state: "running" | "done" | "failed";
  phase: string;
  received: number;
  total: number;
  error: string;
  resultPath: string;
}

const DONE_KEEP_MS = 4000;
const MAX_TOASTS = 4;

export default function CollectToasts() {
  const { t } = useTranslation();
  const [toasts, setToasts] = useState<CollectProgress[]>([]);

  useEffect(() => {
    const unlisten = listen<CollectProgress>("collect-task-progress", (event) => {
      const task = event.payload;
      setToasts((prev) => {
        const next = [task, ...prev.filter((item) => item.taskId !== task.taskId)];
        return next.slice(0, MAX_TOASTS);
      });
      if (task.state === "done") {
        window.setTimeout(() => {
          setToasts((prev) => prev.filter((item) => item.taskId !== task.taskId));
        }, DONE_KEEP_MS);
      }
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, []);

  const dismiss = useCallback((taskId: string) => {
    setToasts((prev) => prev.filter((toast) => toast.taskId !== taskId));
  }, []);

  const retry = useCallback(
    (toast: CollectProgress) => {
      void invoke("collect_submit_manual", {
        url: toast.url,
        filename: toast.filename,
        group: toast.group,
      }).catch(() => {
        // 重试失败保持原 toast（提交命令自身抛错说明 URL 非法等，无新事件）。
      });
      dismiss(toast.taskId);
    },
    [dismiss],
  );

  if (toasts.length === 0) return null;

  return (
    <div className="api-toast-container collect-toast-container">
      {toasts.map((toast) => {
        const percent =
          toast.total > 0 ? Math.min(100, Math.round((toast.received / toast.total) * 100)) : null;
        const failed = toast.state === "failed";
        const done = toast.state === "done";
        return (
          <div key={toast.taskId} className="api-toast">
            <div className={`api-toast-icon collect-toast-icon${done ? " ok" : ""}${failed ? " failed" : ""}`}>
              {done ? (
                <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
                  <path d="M20 6L9 17l-5-5" />
                </svg>
              ) : (
                Icons.collectFolder
              )}
            </div>
            <div className="api-toast-body">
              <span className="api-toast-title">{toast.filename}</span>
              <span className="api-toast-sub collect-toast-percent-row">
                {failed ? toast.error : done ? `${toast.group || t("collect.ungrouped")} · ${t("collect.ingested")}` : toast.phase}
                {!failed && !done && percent != null && (
                  <span className="collect-toast-percent">{percent}%</span>
                )}
              </span>
              {!failed && !done && (
                <div className="collect-toast-progress" role="status">
                  <div
                    className="collect-toast-progress-fill"
                    style={{ width: `${percent ?? 15}%`, opacity: percent == null ? 0.5 : 1 }}
                  />
                </div>
              )}
              {(failed || done) && (
                <div className="collect-toast-actions">
                  {failed && (
                    <button className="ui-btn" onClick={() => retry(toast)}>
                      {t("collect.retry")}
                    </button>
                  )}
                  <button
                    className="collect-toast-dismiss"
                    onClick={() => dismiss(toast.taskId)}
                    aria-label={t("common.close")}
                  >
                    {Icons.close}
                  </button>
                </div>
              )}
            </div>
          </div>
        );
      })}
    </div>
  );
}
