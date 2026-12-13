// 浏览器扩展状态卡（设置 → 采集）：只显示连接状态。配对已全自动——
// 扩展 service worker 启动/请求失败时经 /collect/hello（Origin 门禁，
// 本机回环）自动握手拿端口+口令，无需任何人工配对码；扩展选项页保留
// 折叠的「高级：手动配对」仅作极端环境兜底（自动发现失败时）。
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { InfoTip } from "../../../components/ui";

interface CollectServerInfo {
  running: boolean;
  origin: string;
  port: number;
}

export function ExtensionStatusCard() {
  const { t } = useTranslation();
  const [info, setInfo] = useState<CollectServerInfo | null>(null);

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
    </div>
  );
}
