// 局域网分享卡（设置 → 采集，第三张）：开关 / 地址与复制 / 二维码 /
// 端口 / 重生成口令。自持久化卡：开关与端口改动即时调命令（Rust 侧
// 落库 + 起停监听），二维码在开启且拿到局域网地址时才出（白垫卡片，
// 手机扫码直达上传页）。安全边界（明文 HTTP + 口令门）写在 InfoTip。
import { useCallback, useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { InfoTip, Segmented } from "../ui";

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
  const [qrUrl, setQrUrl] = useState("");
  const [portDraft, setPortDraft] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const portInputRef = useRef<HTMLInputElement | null>(null);

  const refresh = useCallback(async () => {
    try {
      const next = await invoke<LanShareInfo>("get_lan_share_info");
      setInfo(next);
      setPortDraft(next.enabled ? String(next.port) : "");
      if (next.enabled && next.url) {
        setQrUrl(await invoke<string>("lan_share_qrcode"));
      } else {
        setQrUrl("");
      }
    } catch (e) {
      console.error("[lan] get_lan_share_info failed:", e);
    }
  }, []);

  useEffect(() => {
    void refresh();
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

  const copyUrl = async () => {
    if (!info?.url) return;
    try {
      await navigator.clipboard.writeText(info.url);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // 剪贴板不可用：静默（URL 就在卡上，可手动选中）。
    }
  };

  const enabled = info?.enabled ?? false;

  return (
    <div className="settings-card">
      <div className="settings-card-subtitle">{t("settings.lanShareCard")}</div>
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

      {enabled && info?.url && (
        <>
          <div className="settings-row">
            <div className="settings-row-label">{t("settings.lanShareUrl")}</div>
            <span className="settings-collect-pairing">
              <code className="settings-collect-code">{info.url}</code>
              <button type="button" className="ui-btn" onClick={() => void copyUrl()}>
                {copied ? t("common.copied") : t("common.copy")}
              </button>
            </span>
          </div>
          <div className="settings-lan-qr-row">
            {qrUrl ? (
              <div className="settings-lan-qr">
                <img src={qrUrl} alt={t("settings.lanShareQrAlt")} />
              </div>
            ) : (
              <div className="settings-lan-qr settings-lan-qr-empty">
                {t("settings.lanShareUnavailable")}
              </div>
            )}
            <div className="settings-lan-qr-side">
              <div className="settings-lan-qr-note">{t("settings.lanShareQrHint")}</div>
              <button type="button" className="ui-btn" onClick={() => void regenerate()}>
                {t("settings.lanShareRegenerate")}
              </button>
            </div>
          </div>
        </>
      )}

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
