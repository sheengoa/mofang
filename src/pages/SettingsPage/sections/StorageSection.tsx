import { useState } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { invokeNativeDialog } from "../../../utils/nativeDialogGuard";
import { relaunch } from "@tauri-apps/plugin-process";
import { useSettingsStore } from "../../../stores/settingsStore";
import { ConfirmDialog } from "../../../components/ConfirmDialog";
import { TranscriptionSettingsCard } from "./TranscriptionSettingsCard";
import { InfoTip, Toggle } from "../../../components/ui";

interface StorageSectionProps {
  storagePath: string;
  setStoragePath: (path: string) => void;
}

export function StorageSection({
  storagePath,
  setStoragePath,
}: StorageSectionProps) {
  const { t } = useTranslation();
  const ocrSearchEnabled = useSettingsStore((s) => s.ocrSearchEnabled);
  const setOcrSearchEnabled = useSettingsStore((s) => s.setOcrSearchEnabled);
  const [needRestart, setNeedRestart] = useState(false);
  // 迁移确认走应用内 ConfirmDialog：WebView 禁用 window.confirm（恒返回
  // false），此前「迁移」分支在 Windows 上用户永远无法触达，只会静默
  // 走不迁移分支。
  const [pendingMigratePath, setPendingMigratePath] = useState<string | null>(
    null,
  );
  const [error, setError] = useState<string | null>(null);

  const handleChangeFolder = async () => {
    try {
      const folder = await invokeNativeDialog<string>("select_storage_folder");
      if (!folder) return;

      // 是否迁移现有数据：确认 → set_setting（完整迁移）；取消 → 仅改路径。
      setPendingMigratePath(folder);
    } catch (e) {
      // 用户取消选择或选择超时：给出可见反馈，不再静默吞掉。
      console.error("select_storage_folder failed:", e);
      setError(String(e));
    }
  };

  const applyStoragePath = async (folder: string, migrate: boolean) => {
    try {
      if (migrate) {
        await invoke("set_setting", { key: "storage_path", value: folder });
      } else {
        // Just update the path without migrating data
        await invoke("set_setting_skip_migrate", {
          key: "storage_path",
          value: folder,
        });
      }
      setStoragePath(folder);
      setNeedRestart(true);
    } catch (e) {
      // 改路径 / 迁移失败必须可见：迁移是重操作，静默失败会让用户以为
      // 数据已经搬走。不重抛——两处调用点都是确认框回调（onCancel 不接
      // Promise），抛出去只会变成未处理拒绝。
      console.error("apply storage path failed:", e);
      setError(String(e));
    }
  };

  return (
    <div className="settings-section">
      <div className="settings-section-title">{t("settings.storage")}</div>
      <div className="settings-card">
        <div className="settings-row vertical">
          <div className="settings-row-label">
            {t("settings.storagePath")}
            <InfoTip text={t("settings.storagePathHint")} />
          </div>
          <div className="settings-storage-row">
            <span className="settings-storage-path">{storagePath}</span>
            <button
              className="ui-btn"
              onClick={handleChangeFolder}
            >
              {t("settings.changeFolder")}
            </button>
          </div>
          {needRestart && (
            <div className="settings-restart-hint">
              <span>{t("settings.restartHint")}</span>
              <button
                className="settings-restart-btn"
                onClick={() => relaunch()}
              >
                {t("settings.restartNow")}
              </button>
            </div>
          )}
        </div>

        {/* 图片文字检索（OCR）：本地引擎后台提取资源图片的图内文字进搜索。
            开关即时生效（后台线程每轮重读），已提取文本保留。 */}
        <div className="settings-row">
          <div className="settings-row-label">
            {t("settings.ocrSearch")}
            <InfoTip text={t("settings.ocrSearchHint")} />
          </div>
          <Toggle
            checked={ocrSearchEnabled}
            onChange={(next) => void setOcrSearchEnabled(next)}
            ariaLabel={t("settings.ocrSearch")}
          />
        </div>
      </div>

      {/* 语音转文字检索（2026-12-04）：本地 whisper 转写音视频进搜索，
          开关/语言/模型下载自成一张卡（模型行有状态与进度，独立卡片
          保持 OCR 行的轻量形态）。 */}
      <TranscriptionSettingsCard />

      {error && (
        <div className="settings-restart-hint">
          <span>诊断: {error}</span>
        </div>
      )}

      {pendingMigratePath !== null && (
        <ConfirmDialog
          message={t("settings.migratePrompt")}
          hint={t("settings.migratePromptHint")}
          onConfirm={() => {
            void applyStoragePath(pendingMigratePath, true);
          }}
          onCancel={() => {
            void applyStoragePath(pendingMigratePath, false);
          }}
          onDismiss={() => {
            // 遮罩误触视为放弃整个操作：不迁移也不改路径。
            setPendingMigratePath(null);
          }}
        />
      )}
    </div>
  );
}
