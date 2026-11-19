// 更新就绪提示：启动静默下载安装完成后 domain/updater 广播 update-ready，
// 本 toast 给出「立即重启」入口。ApiKeyToast 同骨架（事件驱动、容器复用
// api-toast 家族样式，仅图标配色与堆叠偏移区分）；不自动消失——重启时机
// 由用户决定。
import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { relaunch } from "@tauri-apps/plugin-process";
import { Icons } from "./Icons";

interface ToastItem {
  id: number;
  version: string;
}

let toastCounter = 0;

export default function UpdateReadyToast() {
  const { t } = useTranslation();
  const [toasts, setToasts] = useState<ToastItem[]>([]);

  useEffect(() => {
    const unlisten = listen<{ version: string }>("update-ready", (event) => {
      const item: ToastItem = { id: ++toastCounter, version: event.payload.version };
      setToasts((prev) => [...prev, item]);
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, []);

  const dismiss = useCallback((id: number) => {
    setToasts((prev) => prev.filter((toast) => toast.id !== id));
  }, []);

  if (toasts.length === 0) return null;

  return (
    <div className="api-toast-container update-toast-container">
      {toasts.map((toast) => (
        <div key={toast.id} className="api-toast">
          <div className="api-toast-icon update-toast-icon">
            <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round">
              <path d="M20 6L9 17l-5-5" />
            </svg>
          </div>
          <div className="api-toast-body">
            <span className="api-toast-title">
              {t("settings.about.toastTitle", { version: toast.version })}
            </span>
            <span className="api-toast-sub">{t("settings.about.toastSub")}</span>
            <div className="update-toast-actions">
              <button className="ui-btn" onClick={() => relaunch()}>
                {t("settings.about.restartNow")}
              </button>
              <button
                className="update-toast-dismiss"
                onClick={() => dismiss(toast.id)}
                aria-label={t("common.close")}
              >
                {Icons.close}
              </button>
            </div>
          </div>
        </div>
      ))}
    </div>
  );
}
