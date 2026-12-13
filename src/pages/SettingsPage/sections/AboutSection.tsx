// 关于：版本信息 + 检查更新（可下载安装）+ 自动下载更新开关 + 外链行
// + GitHub Star 横幅。更新流程逻辑在 domain/updater（与 App 启动的静默
// 自动检查共用同一实现），本组件只编排展示状态机。自足分区（零 props），
// 与 BackupSection 同模式：自带 invoke、不依赖外层保存条。
import { useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { relaunch } from "@tauri-apps/plugin-process";
import { InfoTip, Toggle } from "../../../components/ui";
import { Icons } from "../../../components/Icons";
import { useSettingsStore } from "../../../stores/settingsStore";
import {
  APP_DISPLAY_NAME,
  APP_VERSION,
  CHANGELOG_URL,
  REPO_URL,
  SITE_URL,
  openExternalUrl,
} from "../../../domain/appInfo";
import { checkForUpdate, downloadAndInstall, type UpdateProgress } from "../../../domain/updater";
import type { Update } from "@tauri-apps/plugin-updater";

type UpdatePhase =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "upToDate" }
  | { kind: "available"; version: string; body: string | null }
  | { kind: "downloading"; percent: number | null }
  | { kind: "installing" }
  | { kind: "ready"; version: string }
  // detail 存插件原始报错（英文），仅供悬停提示与排查，UI 正文用本地化文案
  | { kind: "error"; message: string; detail?: string };

export function AboutSection() {
  const { t } = useTranslation();
  const autoUpdateEnabled = useSettingsStore((s) => s.autoUpdateEnabled);
  const setAutoUpdateEnabled = useSettingsStore((s) => s.setAutoUpdateEnabled);
  const starBannerDismissed = useSettingsStore((s) => s.starBannerDismissed);
  const dismissStarBanner = useSettingsStore((s) => s.dismissStarBanner);
  const [phase, setPhase] = useState<UpdatePhase>({ kind: "idle" });
  // check() 返回的 Update 实体持有 Rust 侧资源，供下载阶段使用；不入
  // state（非渲染数据），ref 持有即可。
  const updateRef = useRef<Update | null>(null);

  const handleCheck = async () => {
    setPhase({ kind: "checking" });
    try {
      const update = await checkForUpdate();
      // 上一轮检查持有的 Update 资源（含已下载字节）随引用替换显式释放，
      // 避免反复检查在 Rust 侧累积资源句柄。
      const previous = updateRef.current;
      updateRef.current = update;
      if (previous && previous !== update) {
        void previous.close().catch(() => {});
      }
      if (update) {
        setPhase({ kind: "available", version: update.version, body: update.body ?? null });
      } else {
        setPhase({ kind: "upToDate" });
      }
    } catch (e) {
      console.error("检查更新失败:", e);
      setPhase({ kind: "error", message: t("settings.about.checkFailed"), detail: String(e) });
    }
  };

  const handleDownload = async () => {
    const update = updateRef.current;
    if (!update) return;
    const version = phase.kind === "available" ? phase.version : update.version;
    setPhase({ kind: "downloading", percent: null });
    const onProgress = (p: UpdateProgress) => {
      setPhase({ kind: "downloading", percent: p.percent });
    };
    try {
      await downloadAndInstall(update, onProgress);
      // Windows 侧安装器拉起后应用自行退出，走到这里的多为 macOS/Linux。
      setPhase({ kind: "ready", version });
    } catch (e) {
      console.error("下载更新失败:", e);
      setPhase({ kind: "error", message: t("settings.about.installFailed"), detail: String(e) });
    }
  };

  const open = (url: string) => {
    void openExternalUrl(url).catch((e) => console.error("打开链接失败:", e));
  };

  return (
    <div className="settings-section">
      <div className="settings-section-title">{t("settings.nav.about")}</div>
      <div className="settings-card">
        {/* 头部：logo + 名称 + 版本 + 检查更新按钮（logo 即真实应用图标：
            public/logo_top.png 与 src-tauri/icons/icon-1024.png（图标母版，
            任务栏/安装包同源）字节一致，暗/亮双版随主题换装——与 favicon
            同款机制，见 layout.css 的 .sidebar-logo） */}
        <div className="settings-about-header">
          <span className="settings-about-logo" aria-hidden="true">
            <img className="settings-about-logo-dark" src="/logo_top.png" alt="" />
            <img className="settings-about-logo-light" src="/logo_top-light.png" alt="" />
          </span>
          <div className="settings-about-meta">
            <span className="settings-about-name">
              {t("brand.name")} {APP_DISPLAY_NAME}
            </span>
            <span className="settings-about-version">
              {t("settings.about.version")} v{APP_VERSION}
            </span>
          </div>
          <button
            className="ui-btn"
            onClick={() => void handleCheck()}
            disabled={phase.kind === "checking" || phase.kind === "downloading" || phase.kind === "installing"}
          >
            {phase.kind === "checking" ? t("settings.about.checking") : t("settings.about.checkUpdate")}
          </button>
        </div>

        {/* 更新状态区：检查结果 / 下载进度 / 就绪重启 / 行内报错 */}
        {(phase.kind === "upToDate" ||
          phase.kind === "available" ||
          phase.kind === "downloading" ||
          phase.kind === "installing" ||
          phase.kind === "ready" ||
          phase.kind === "error") && (
          <div
            className="settings-about-status-row"
            role={phase.kind === "error" ? "alert" : "status"}
          >
            {phase.kind === "upToDate" && (
              <span className="settings-about-status">
                {Icons.check}
                {t("settings.about.upToDate")}
              </span>
            )}
            {phase.kind === "available" && (
              <>
                <span className="settings-about-status">
                  {t("settings.about.newVersion", { version: phase.version })}
                </span>
                <button className="ui-btn" onClick={() => void handleDownload()}>
                  {t("settings.about.download")}
                </button>
              </>
            )}
            {(phase.kind === "downloading" || phase.kind === "installing") && (
              <>
                <span className="settings-about-status">
                  {phase.kind === "installing"
                    ? t("settings.about.installing")
                    : phase.percent !== null
                      ? t("settings.about.downloading", { percent: phase.percent })
                      : t("settings.about.downloadingIndeterminate")}
                </span>
                {phase.kind === "downloading" && phase.percent !== null && (
                  <span className="settings-about-progress" aria-hidden="true">
                    <i style={{ width: `${phase.percent}%` }} />
                  </span>
                )}
              </>
            )}
            {phase.kind === "ready" && (
              <>
                <span className="settings-about-status">
                  {t("settings.about.ready")}
                </span>
                <button className="ui-btn" onClick={() => relaunch()}>
                  {t("settings.about.restartNow")}
                </button>
              </>
            )}
            {phase.kind === "error" && (
              <>
                <span
                  className="settings-about-status is-error"
                  title={phase.detail}
                >
                  {phase.message}
                </span>
                <button className="ui-btn" onClick={() => void handleCheck()}>
                  {t("settings.about.retry")}
                </button>
              </>
            )}
          </div>
        )}
        {phase.kind === "available" && phase.body && (
          <div className="settings-about-notes">{phase.body}</div>
        )}

        {/* 自动下载更新：即时持久化，App 启动钩子按最新值决定是否静默检查 */}
        <div className="settings-row">
          <div className="settings-row-label">
            {t("settings.about.autoDownload")}
            <InfoTip text={t("settings.about.autoDownloadHint")} />
          </div>
          <Toggle
            checked={autoUpdateEnabled}
            onChange={(next) => void setAutoUpdateEnabled(next)}
            ariaLabel={t("settings.about.autoDownload")}
          />
        </div>

        {/* 外链行：官网 / 更新日志 / 仓库 / 开源许可 */}
        <div className="settings-about-links">
          <button className="ui-btn" onClick={() => open(SITE_URL)}>
            {Icons.link}
            {t("settings.about.officialSite")}
          </button>
          <button className="ui-btn" onClick={() => open(CHANGELOG_URL)}>
            {Icons.clock}
            {t("settings.about.changelog")}
          </button>
          <button className="ui-btn" onClick={() => open(REPO_URL)}>
            {Icons.externalLink}
            {t("settings.about.repo")}
          </button>
          {/* 开源许可：第三方声明随安装包分发（安装目录 ffmpeg/ 下同名可寻），
              此处指向仓库内文件便于在线查看。 */}
          <button
            className="ui-btn"
            onClick={() =>
              open(`${REPO_URL}/blob/main/src-tauri/resources/ffmpeg/THIRD_PARTY_NOTICES.txt`)
            }
          >
            {Icons.link}
            {t("settings.about.license")}
          </button>
        </div>

        {/* Star 横幅：× 关闭后记忆，不再展示 */}
        {!starBannerDismissed && (
          <div className="settings-about-star">
            <span className="settings-about-star-icon" aria-hidden="true">
              {Icons.star}
            </span>
            <span className="settings-about-star-text">{t("settings.about.starBanner")}</span>
            <button className="ui-btn" onClick={() => open(REPO_URL)}>
              {t("settings.about.starAction")}
            </button>
            <button
              className="settings-about-star-close"
              onClick={() => void dismissStarBanner()}
              aria-label={t("common.close")}
            >
              {Icons.close}
            </button>
          </div>
        )}
      </div>
    </div>
  );
}
