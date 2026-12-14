// 浏览器插件安装引导面板（设置 → 采集 → 浏览器扩展卡内）：三步侧载流程
// + 两个动作（复制扩展管理页地址、打开插件目录）。纯展示组件——状态与
// 动作都在 ExtensionStatusCard。单独成文件是 fast-refresh 约束（组件文件
// 只出组件）。
// 插件文件随安装包落地，这里不提供任何下载入口：找不到随包目录即安装
// 不完整，出路是重新安装墨坊。
import { useTranslation } from "react-i18next";
import { Icons } from "../../../components/Icons";

/** 可复制的三项：两个浏览器的扩展管理页地址 + 插件目录路径。 */
export type ExtensionCopyKey = "chrome" | "edge" | "dir";

/** 扩展管理页地址（Chromium 系通用 schemes）。地址由浏览器保留，外部程序
 * 拉不起，只能让用户自己粘到地址栏——所以给的是「明文地址 + 复制按钮」
 * 而非跳转。 */
const BROWSERS: ReadonlyArray<{
  key: ExtensionCopyKey;
  address: string;
  labelKey: string;
}> = [
  { key: "chrome", address: "chrome://extensions", labelKey: "settings.collectInstallChrome" },
  { key: "edge", address: "edge://extensions", labelKey: "settings.collectInstallEdge" },
];

export function ExtensionInstallPanel(props: {
  /** 可供「加载已解压的扩展」直接选中的目录；解析失败为 null（原因见 dirError）。 */
  dir: string | null;
  dirError: string | null;
  /** 刚复制过的按钮（约 1.6s 内显示「已复制」）。 */
  copiedKey: ExtensionCopyKey | null;
  onCopy: (key: ExtensionCopyKey, text: string) => void;
  onOpenDir: () => void;
}) {
  const { t } = useTranslation();
  const dirMissing = props.dir === null;
  return (
    <div className="settings-extension-guide">
      <p className="settings-extension-note">{t("settings.collectInstallIntro")}</p>
      <ol className="settings-extension-steps">
        <li className="settings-extension-step">
          <span className="settings-extension-num" aria-hidden="true">1</span>
          <div className="settings-extension-step-body">
            <span>{t("settings.collectInstallStep1")}</span>
            {/* 地址明文可见、可选中：复制只是快捷方式——剪贴板不可用时用户
                仍看得见该往地址栏里粘什么（实测嵌入式浏览器里写入会静默失败）。 */}
            <div className="settings-extension-addresses">
              {BROWSERS.map((browser) => (
                <div key={browser.key} className="settings-extension-address">
                  <button
                    type="button"
                    className="ui-btn"
                    title={`${t("common.copy")} ${browser.address}`}
                    onClick={() => props.onCopy(browser.key, browser.address)}
                  >
                    {Icons.copy}
                    <span>
                      {props.copiedKey === browser.key ? t("common.copied") : t(browser.labelKey)}
                    </span>
                  </button>
                  <code className="settings-extension-path">{browser.address}</code>
                </div>
              ))}
            </div>
          </div>
        </li>
        <li className="settings-extension-step">
          <span className="settings-extension-num" aria-hidden="true">2</span>
          <div className="settings-extension-step-body">
            <span>{t("settings.collectInstallStep2")}</span>
          </div>
        </li>
        <li className="settings-extension-step">
          <span className="settings-extension-num" aria-hidden="true">3</span>
          <div className="settings-extension-step-body">
            <span>{t("settings.collectInstallStep3")}</span>
            <code className="settings-extension-path" title={props.dir ?? undefined}>
              {props.dir ?? t("settings.collectInstallDirMissing")}
            </code>
            <div className="settings-extension-actions">
              <button type="button" className="ui-btn" onClick={props.onOpenDir} disabled={dirMissing}>
                {Icons.folderOpen}
                <span>{t("settings.collectInstallOpenDir")}</span>
              </button>
              <button
                type="button"
                className="ui-btn"
                onClick={() => props.dir && props.onCopy("dir", props.dir)}
                disabled={dirMissing}
              >
                {Icons.copy}
                <span>{props.copiedKey === "dir" ? t("common.copied") : t("common.copy")}</span>
              </button>
            </div>
          </div>
        </li>
      </ol>
      {props.dirError && (
        <div className="ui-error" role="alert">
          {props.dirError}
        </div>
      )}
      <p className="settings-extension-note">{t("settings.collectInstallDone")}</p>
    </div>
  );
}
