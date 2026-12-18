// 局域网分享卡（设置 → 采集，第三张）：开关 / 口令重生成 / 端口。纯配置
// 卡——二维码与地址在资源库页工具栏「手机上传」（usePhoneUpload）与
// 「手机上传」分组空态卡呼出：动作型功能长在动作发生的地方，设置页只管
// 配置。自持久化：开关与端口改动即时调命令（Rust 侧落库 + 起停监听）。
// 静态说明（入口指引、安全边界）一律收进 InfoTip 悬停气泡（守卫规则 22），
// 不占可见行。
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { InfoTip, Segmented } from "../../../components/ui";

interface LanShareInfo {
  enabled: boolean;
  port: number;
  url: string;
  localIp: string;
  token: string;
}

export function LanShareCard() {
  const { t } = useTranslation();
  const [info, setInfo] = useState<LanShareInfo | null>(null);
  const [portDraft, setPortDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const portInputRef = useRef<HTMLInputElement | null>(null);

  const refresh = useCallback(async () => {
    try {
      const next = await invoke<LanShareInfo>("get_lan_share_info");
      setInfo(next);
      setPortDraft(next.enabled ? String(next.port) : "");
    } catch (e) {
      console.error("[lan] get_lan_share_info failed:", e);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // 开关/口令/端口在其他入口（资源页弹层、空态卡）改动时同步刷新本卡。
  useEffect(() => {
    const unlisten = listen("lan-share-changed", () => {
      void refresh();
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [refresh]);

  const toggle = async (value: string) => {
    setError(null);
    const enabled = value === "on";
    try {
      await invoke("set_lan_share_enabled", { enabled });
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  };

  const regenerate = async () => {
    setError(null);
    try {
      await invoke("regenerate_lan_share_token");
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  };

  const applyPort = async () => {
    const port = Number.parseInt(portDraft.trim(), 10);
    if (!Number.isFinite(port) || port <= 0 || port > 65535) {
      setError(t("settings.lanSharePortInvalid"));
      return;
    }
    setError(null);
    try {
      await invoke("set_lan_share_port", { port });
      await refresh();
      portInputRef.current?.blur();
    } catch (e) {
      setError(String(e));
    }
  };

  const enabled = info?.enabled ?? false;

  return (
    <div className="settings-card">
      <div className="settings-card-subtitle">
        {t("settings.lanShareCard")}
        <InfoTip text={t("settings.lanShareEntryHint")} />
      </div>
      <div className="settings-row">
        <div className="settings-row-label">
          {t("settings.lanShareEnable")}
          <InfoTip text={t("settings.lanShareHint")} />
        </div>
        <Segmented
          value={enabled ? "on" : "off"}
          ariaLabel={t("settings.lanShareEnable")}
          options={[
            { value: "off", label: t("settings.lanShareOff") },
            { value: "on", label: t("settings.lanShareOn") },
          ]}
          onChange={(value) => void toggle(value)}
        />
      </div>
      <div className="settings-row">
        <div className="settings-row-label">{t("settings.lanShareRegenerate")}</div>
        <button type="button" className="ui-btn" onClick={() => void regenerate()}>
          {t("settings.lanShareRegenerate")}
        </button>
      </div>

      <div className="settings-row">
        <div className="settings-row-label">{t("settings.lanSharePort")}</div>
        <span className="settings-lan-port">
          <input
            ref={portInputRef}
            type="text"
            className="settings-input settings-lan-port-input"
            value={portDraft}
            placeholder={String(info?.port ?? 52790)}
            aria-label={t("settings.lanSharePort")}
            onChange={(e) => setPortDraft(e.target.value.replace(/\D/g, ""))}
            onKeyDown={(e) => {
              if (e.key === "Enter") void applyPort();
            }}
          />
          <button type="button" className="ui-btn" onClick={() => void applyPort()}>
            {t("settings.lanSharePortApply")}
          </button>
        </span>
      </div>

      {error && (
        <div className="ui-error" role="alert">
          {error}
        </div>
      )}
    </div>
  );
}
