// 采集进度 toast：扩展/手动提交的采集任务经 collect-task-progress 事件
// 推送到主窗右下角（api-toast 家族第四层堆叠）。进行中显示阶段文案
// （下载中/合流中/入库中）+ 细进度条（total 未知时不确定态）；成功 4s
// 自动消失，失败驻留提供「重试」（同 URL/文件名/分组再投一单）。事件
// 即全量任务快照，按 taskId upsert。
// 补漏：主窗隐藏/最小化期间落定的任务，事件推了也没人看见、4s 后自灭；
// 窗口重新可见时按 finishedAtMs 新鲜度拉 collect_recent_tasks 补展示
// （只认未见过的任务，dismiss 过的不复活）。
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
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
  /** done/failed 落定时刻（epoch ms；running 恒 0）——补漏新鲜度依据。 */
  finishedAtMs: number;
}

const DONE_KEEP_MS = 4000;
const MAX_TOASTS = 4;
/** 重新可见时补展示的回看窗口：隐藏期间落定的任务，10 分钟内算新闻。 */
const MISSED_WINDOW_MS = 10 * 60 * 1000;

export default function CollectToasts() {
  const { t } = useTranslation();
  const [toasts, setToasts] = useState<CollectProgress[]>([]);
  // 见过的任务 id：事件已推过的，补漏拉取不再重新弹出。
  const seenRef = useRef<Set<string>>(new Set());

  const scheduleAutoDismiss = useCallback((task: CollectProgress) => {
    if (task.state !== "done") return;
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((item) => item.taskId !== task.taskId));
    }, DONE_KEEP_MS);
  }, []);

  // 补漏收编：逐条去重（seen 过的跳过），新任务置顶插入并排定自动消失。
  const adopt = useCallback(
    (tasks: CollectProgress[]) => {
      const fresh = tasks.filter((task) => task?.taskId && !seenRef.current.has(task.taskId));
      if (fresh.length === 0) return;
      for (const task of fresh) seenRef.current.add(task.taskId);
      setToasts((prev) => {
        let next = prev;
        for (const task of fresh) {
          next = [task, ...next.filter((item) => item.taskId !== task.taskId)];
        }
        return next.slice(0, MAX_TOASTS);
      });
      for (const task of fresh) scheduleAutoDismiss(task);
    },
    [scheduleAutoDismiss],
  );

  useEffect(() => {
    const unlisten = listen<CollectProgress>("collect-task-progress", (event) => {
      const task = event.payload;
      if (!task?.taskId) return;
      seenRef.current.add(task.taskId);
      setToasts((prev) => [task, ...prev.filter((item) => item.taskId !== task.taskId)].slice(0, MAX_TOASTS));
      scheduleAutoDismiss(task);
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [scheduleAutoDismiss]);

  // 挂载 + 重新可见（visibilitychange；hide/show 之间 WebView2 不总触发
  // 它，获得焦点再兜一次底）各拉一次最近任务补漏。去重 + 时间窗让重复
  // 拉取无副作用。
  useEffect(() => {
    const pull = () => {
      invoke<CollectProgress[]>("collect_recent_tasks")
        .then((tasks) => {
          const now = Date.now();
          adopt(
            (Array.isArray(tasks) ? tasks : []).filter(
              (task) =>
                task.state === "running" ||
                (typeof task.finishedAtMs === "number" && now - task.finishedAtMs <= MISSED_WINDOW_MS),
            ),
          );
        })
        .catch(() => {});
    };
    pull();
    const onVisibility = () => {
      if (document.visibilityState === "visible") pull();
    };
    document.addEventListener("visibilitychange", onVisibility);
    const unlistenFocus = getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) pull();
    });
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      void unlistenFocus.then((fn) => fn());
    };
  }, [adopt]);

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
