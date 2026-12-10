// 浏览器扩展配对卡（设置 → 采集）：连接状态、配对码展示/复制/重生成。
// 配对码 = 端口 + 口令打包（extension/src/lib/pairing.ts 与扩展选项页共
// 用同一编解码），口令落库经 secret 封存；重新生成即踢掉旧配对（内存
// 即生效，下一次扩展请求即 403）。
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { InfoTip } from "../ui";
import { encodePairingCode } from "../../../extension/src/lib/pairing";

interface CollectServerInfo {
  running: boolean;
  origin: string;
  port: number;
  token: string;
}

export function ExtensionPairingCard() {
  const { t } = useTranslation();
  const [info, setInfo] = useState<CollectServerInfo | null>(null);
  const [copied, setCopied] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setInfo(await invoke<CollectServerInfo>("get_collect_server_info"));
    } catch (error) {
      // mock 未覆盖或真机失败时静默（状态行保持未加载），不打断设置页。
      console.error("[collect] get_collect_server_info failed:", error);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  let pairingCode = "";
  try {
    if (info?.running && info.token) {
      pairingCode = encodePairingCode({ port: info.port, token: info.token });
    }
  } catch {
    pairingCode = "";
  }

  const copyCode = async () => {
    if (!pairingCode) return;
    try {
      await navigator.clipboard.writeText(pairingCode);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1600);
    } catch {
      // 剪贴板不可用（非安全上下文等）：静默，用户可手动选中复制。
    }
  };

  const regenerate = async () => {
    try {
      const token = await invoke<string>("regenerate_collect_token");
      setInfo((prev) => (prev ? { ...prev, token } : prev));
    } catch (error) {
      console.error("[collect] regenerate_collect_token failed:", error);
    }
  };

  return (
    <div className="settings-card">
      <div className="settings-card-subtitle">{t("settings.collectExtensionCard")}</div>
      <div className="settings-row">
        <div className="settings-row-label">
          {t("settings.collectConnStatus")}
          <InfoTip text={t("settings.collectExtensionHint")} />
        </div>
        <span className={`settings-collect-ok${info?.running ? " ok" : ""}`}>
          {info?.running
            ? t("settings.collectConnected", { origin: info.origin })
            : t("settings.collectNotRunning")}
        </span>
      </div>
      <div className="settings-row">
        <div className="settings-row-label">{t("settings.collectPairingCode")}</div>
        <span className="settings-collect-pairing">
          {pairingCode ? (
            <>
              <code className="settings-collect-code">{pairingCode}</code>
              <button type="button" className="ui-btn" onClick={() => void copyCode()}>
                {copied ? t("common.copied") : t("common.copy")}
              </button>
              <button type="button" className="ui-btn" onClick={() => void regenerate()}>
                {t("settings.collectRegenerate")}
              </button>
            </>
          ) : (
            <span className="settings-collect-muted">—</span>
          )}
        </span>
      </div>
    </div>
  );
}
