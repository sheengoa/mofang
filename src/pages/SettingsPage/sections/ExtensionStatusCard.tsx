// 浏览器扩展状态卡（设置 → 采集）：连接状态 + 安装引导。配对已全自动——
// 扩展 service worker 启动/请求失败时经 /collect/hello（Origin 门禁，本机
// 回环）自动握手拿端口+口令，无需任何人工配对码；扩展选项页保留折叠的
// 「高级：手动配对」仅作极端环境兜底（自动发现失败时）。
//
// 状态语义（2026-12-13 修正）：此前只要采集服务在跑就显示「已连接」，没装
// 插件的用户看到的也是「已连接」，而卡里没有任何安装入口——插件包只挂在
// GitHub Release。现按「插件连上来过没有」分三态；服务在跑且插件从未连过
// 时默认展开安装引导（插件目录随安装包落地，见 extension_install.rs），
// 插件一连上即自动收起。用户手动展开/收起后以其选择为准。
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { InfoTip } from "../../../components/ui";
import { ExtensionInstallPanel, type ExtensionCopyKey } from "./ExtensionInstallPanel";

interface CollectServerInfo {
  running: boolean;
  origin: string;
  port: number;
  /** 插件最近一次连上来的时刻（epoch ms）；null = 从未连过。 */
  extensionSeenAtMs: number | null;
}

export function ExtensionStatusCard() {
  const { t } = useTranslation();
  const [info, setInfo] = useState<CollectServerInfo | null>(null);
  const [dir, setDir] = useState<string | null>(null);
  const [dirError, setDirError] = useState<string | null>(null);
  const [copiedKey, setCopiedKey] = useState<ExtensionCopyKey | null>(null);
  // null = 跟随默认（未连过展开、已连接收起）；用户点过按钮后以其选择为准。
  const [guideOverride, setGuideOverride] = useState<boolean | null>(null);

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

  // 状态未加载时不按「未连过」默认展开——已装插件的用户不该看到引导
  // 闪一下又收起。
  const seen = info?.extensionSeenAtMs != null;
  const guideVisible = guideOverride ?? Boolean(info?.running && !seen);

  // 引导展开时才取目录（解析可能含 AppImage 的同步落盘，不必每次进设置页都做）。
  const loadDir = useCallback(async () => {
    try {
      setDir(await invoke<string>("get_extension_dir"));
      setDirError(null);
    } catch (error) {
      // 随包目录缺失 = 安装不完整（开发构建则多半是后端尚未重新编译）：
      // 面板内给出原因，出路是重新安装墨坊——不提供任何下载入口。
      setDir(null);
      setDirError(String(error));
    }
  }, []);

  useEffect(() => {
    if (guideVisible) void loadDir();
  }, [guideVisible, loadDir]);

  // 引导开着的时候插件装好：Rust 侧首次检测到即 emit，状态当场翻成
  // 「已连接」，引导随之自动收起——用户不必关掉重开设置页来确认。
  useEffect(() => {
    const unlisten = listen("collect-extension-seen", () => {
      void refresh();
    });
    return () => {
      void unlisten.then((fn) => fn());
    };
  }, [refresh]);

  const copy = useCallback(async (key: ExtensionCopyKey, text: string) => {
    try {
      await navigator.clipboard.writeText(text);
      setCopiedKey(key);
      window.setTimeout(() => setCopiedKey((current) => (current === key ? null : current)), 1600);
    } catch {
      // 剪贴板不可用：静默（地址与路径就在面板上，可手动选中复制）。
    }
  }, []);

  const openDir = useCallback(async () => {
    try {
      await invoke("open_extension_dir");
    } catch (error) {
      setDirError(String(error));
    }
  }, []);

  const status = !info?.running
    ? t("settings.collectNotRunning")
    : info.extensionSeenAtMs != null
      ? t("settings.collectConnected", { origin: info.origin })
      : t("settings.collectNotDetected");

  return (
    <div className="settings-card">
      <div className="settings-card-subtitle">{t("settings.collectExtensionCard")}</div>
      <div className="settings-row">
        <div className="settings-row-label">
          {t("settings.collectConnStatus")}
          <InfoTip text={t("settings.collectExtensionHint")} />
        </div>
        <span className={`settings-collect-ok${seen ? " ok" : ""}`}>{status}</span>
      </div>
      <div className="settings-row">
        <div className="settings-row-label">{t("settings.collectInstallGuide")}</div>
        <button
          type="button"
          className="ui-btn"
          onClick={() => setGuideOverride(!guideVisible)}
          aria-expanded={guideVisible}
        >
          {guideVisible ? t("settings.collectInstallHide") : t("settings.collectInstallShow")}
        </button>
      </div>
      {guideVisible && (
        <ExtensionInstallPanel
          dir={dir}
          dirError={dirError}
          copiedKey={copiedKey}
          onCopy={(key, text) => void copy(key, text)}
          onOpenDir={() => void openDir()}
        />
      )}
    </div>
  );
}
