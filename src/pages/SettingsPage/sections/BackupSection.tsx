// 备份与恢复：入口在设置页存储区块之下，交互与存储迁移同款
// （应用内确认对话框 + 重启提示）。导出默认不含资源库——它本身就是
// 普通文件夹；导入前展示概要并校验，通过后写 storage_path 重启切换。
import { useCallback, useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { invoke } from "@tauri-apps/api/core";
import { invokeNativeDialog } from "../../../utils/nativeDialogGuard";
import { useSettingsStore, AUTO_BACKUP_KEEP_OPTIONS } from "../../../stores/settingsStore";
import { InfoTip, IosSelect, Toggle } from "../../../components/ui";
import { listen } from "@tauri-apps/api/event";
import { relaunch } from "@tauri-apps/plugin-process";

interface BackupManifestView {
  format_version: number;
  app_version: string;
  exported_at: string;
  includes_library: boolean;
  library_path: string;
  table_counts: Record<string, number>;
}

type ImportSelection = {
  zipPath: string;
  manifest: BackupManifestView;
  libraryTarget: string | null;
  /** 加密备份的解密密码（裸 zip 为 null）：只在本组件内存里流转，
   *  不进 settingsStore——导入密码是「这一次」的凭据，不持久化。 */
  password: string | null;
};

export function BackupSection() {
  const { t } = useTranslation();
  const [includeLibrary, setIncludeLibrary] = useState(false);
  const [exporting, setExporting] = useState(false);
  const [exportProcessed, setExportProcessed] = useState(0);
  const [importing, setImporting] = useState(false);
  const [importProcessed, setImportProcessed] = useState(0);
  const [selection, setSelection] = useState<ImportSelection | null>(null);
  const [needRestart, setNeedRestart] = useState(false);
  // 导入后巡检出的「记录在、文件无」条数（后端只读核对返回）。
  const [missingFilesCount, setMissingFilesCount] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);
  // 加密备份导入：预览失败报「已加密」时弹出密码输入（未解密前无概要
  // 卡），重读成功才进入正式选择态。
  const [pendingEncryptedZip, setPendingEncryptedZip] = useState<string | null>(null);
  const [importPassword, setImportPassword] = useState("");

  // ── 自动备份（auto_backup.rs）：配置在 settingsStore，本卡只做交互 ──
  const autoBackupEnabled = useSettingsStore((s) => s.autoBackupEnabled);
  const autoBackupDir = useSettingsStore((s) => s.autoBackupDir);
  const autoBackupKeepCount = useSettingsStore((s) => s.autoBackupKeepCount);
  const setAutoBackupEnabled = useSettingsStore((s) => s.setAutoBackupEnabled);
  const setAutoBackupDir = useSettingsStore((s) => s.setAutoBackupDir);
  const setAutoBackupKeepCount = useSettingsStore((s) => s.setAutoBackupKeepCount);
  // 备份密码（导出与自动备份共用）：输入态在本组件（避免逐键落库），
  // 失焦/切字段才持久化。
  const backupPassword = useSettingsStore((s) => s.backupPassword);
  const setBackupPassword = useSettingsStore((s) => s.setBackupPassword);
  const [exportPasswordDraft, setExportPasswordDraft] = useState<string | null>(null);
  const [autoRunning, setAutoRunning] = useState(false);
  // 上次成功备份时间：Rust 写 auto_backup_last_at，本组件经 get_setting
  // 读取（装载后取一次 + 每轮完成广播 auto-backup-changed 时刷新）。
  const [autoLastAtMs, setAutoLastAtMs] = useState<number | null>(null);

  useEffect(() => {
    // 进度事件由后端按处理条数节流（每 200/500 条一条），只做量级展示。
    const unlisten = listen<{ phase: string; processed: number }>(
      "backup-progress",
      (event) => {
        if (event.payload.phase === "export") setExportProcessed(event.payload.processed);
        if (event.payload.phase === "import") setImportProcessed(event.payload.processed);
      },
    );
    return () => {
      void unlisten.then((off) => off());
    };
  }, []);

  const guard = (e: unknown) => {
    const message = String(e);
    // 对话框取消/超时不算失败，保持既有 select_* 命令的语义。
    if (message.includes("cancelled") || message.includes("timeout")) return;
    console.error("backup action failed:", e);
    setError(message);
  };

  const refreshAutoLastAt = useCallback(async () => {
    try {
      const raw = await invoke<string>("get_setting", { key: "auto_backup_last_at" });
      const ms = Number.parseInt((raw || "").trim(), 10);
      setAutoLastAtMs(Number.isFinite(ms) && ms > 0 ? ms : null);
    } catch {
      // 读取失败（环境无命令等）保持空态展示。
    }
  }, []);

  useEffect(() => {
    void refreshAutoLastAt();
    // 后台线程每轮成功后广播（含「立即备份一次」）：刷新上次备份显示。
    const unlisten = listen("auto-backup-changed", () => void refreshAutoLastAt());
    return () => {
      void unlisten.then((off) => off());
    };
  }, [refreshAutoLastAt]);

  // 开启守卫：未选目录先弹目录选择，取消则保持关闭——不产生「开着但
  // 无处可写」的空转状态。
  const handleToggleAuto = async (next: boolean) => {
    setError(null);
    if (next && !autoBackupDir) {
      try {
        const folder = await invokeNativeDialog<string>("select_backup_folder");
        if (!folder) return;
        await setAutoBackupDir(folder);
        await setAutoBackupEnabled(true);
      } catch (e) {
        guard(e);
      }
      return;
    }
    await setAutoBackupEnabled(next);
  };

  const handlePickAutoDir = async () => {
    setError(null);
    try {
      const folder = await invokeNativeDialog<string>("select_backup_folder");
      if (!folder) return;
      await setAutoBackupDir(folder);
    } catch (e) {
      guard(e);
    }
  };

  const handleOpenAutoDir = async () => {
    try {
      await invoke("open_backup_folder");
    } catch (e) {
      guard(e);
    }
  };

  const handleRunAutoNow = async () => {
    setError(null);
    setAutoRunning(true);
    try {
      await invoke<number>("run_auto_backup_now");
    } catch (e) {
      guard(e);
    } finally {
      setAutoRunning(false);
    }
  };

  const handleExport = async () => {
    setError(null);
    try {
      const target = await invokeNativeDialog<string>("select_backup_save_path");
      if (!target) return;
      setExporting(true);
      setExportProcessed(0);
      await invoke("export_backup", { targetZip: target, includeLibrary });
    } catch (e) {
      guard(e);
    } finally {
      setExporting(false);
    }
  };

  // 备份密码失焦持久化：空串 = 不加密（后端按空值跳过加密分支）。
  const commitExportPassword = () => {
    if (exportPasswordDraft === null) return;
    setExportPasswordDraft(null);
    if (exportPasswordDraft !== backupPassword) {
      void setBackupPassword(exportPasswordDraft);
    }
  };

  const handleCancelExport = async () => {
    try {
      await invoke("cancel_backup_export");
    } catch (e) {
      guard(e);
    }
  };

  const handlePickBackup = async () => {
    setError(null);
    try {
      const zipPath = await invokeNativeDialog<string>("select_backup_zip_path");
      if (!zipPath) return;
      try {
        const manifest = await invoke<BackupManifestView>("preview_backup", {
          zipPath,
          password: null,
        });
        setSelection({
          zipPath,
          manifest,
          libraryTarget: manifest.includes_library ? manifest.library_path : null,
          password: null,
        });
      } catch (previewError) {
        // 加密备份未给密码：预览走不下去，转密码输入态（非报错）——
        // 用户在密码卡里输入后经 handleDecryptPreview 重读。
        if (String(previewError).includes("已加密")) {
          setPendingEncryptedZip(zipPath);
          setImportPassword("");
          return;
        }
        throw previewError;
      }
    } catch (e) {
      guard(e);
    }
  };

  const handleDecryptPreview = async () => {
    if (!pendingEncryptedZip) return;
    setError(null);
    try {
      const manifest = await invoke<BackupManifestView>("preview_backup", {
        zipPath: pendingEncryptedZip,
        password: importPassword,
      });
      setSelection({
        zipPath: pendingEncryptedZip,
        manifest,
        libraryTarget: manifest.includes_library ? manifest.library_path : null,
        password: importPassword,
      });
      setPendingEncryptedZip(null);
      setImportPassword("");
    } catch (e) {
      guard(e);
    }
  };

  const handlePickLibraryTarget = async () => {
    try {
      const folder = await invokeNativeDialog<string>("select_resource_library_folder");
      if (!folder) return;
      setSelection((current) => (current === null ? current : { ...current, libraryTarget: folder }));
    } catch (e) {
      guard(e);
    }
  };

  const handleImport = async () => {
    if (selection === null) return;
    setError(null);
    setMissingFilesCount(null);
    setImporting(true);
    setImportProcessed(0);
    try {
      const result = await invoke<{ missing_files: string[] }>("import_backup", {
        zipPath: selection.zipPath,
        password: selection.password,
        restoreLibraryTo: selection.libraryTarget,
      });
      setMissingFilesCount(result.missing_files?.length ?? 0);
      setSelection(null);
      setNeedRestart(true);
    } catch (e) {
      guard(e);
    } finally {
      setImporting(false);
    }
  };

  const summary = (manifest: BackupManifestView) => {
    const parts = [
      `${t("settings.backupSummaryRecords")} ${manifest.table_counts.clipboard_records ?? 0}`,
      `${t("settings.backupSummaryPhrases")} ${manifest.table_counts.phrases ?? 0}`,
      `${t("settings.backupSummaryGroups")} ${manifest.table_counts.phrase_groups ?? 0}`,
    ];
    return parts.join(" · ");
  };

  return (
    <div className="settings-section">
      <div className="settings-section-title">{t("settings.backupTitle")}</div>
      <div className="settings-card">
        <div className="settings-row vertical">
          <div className="settings-row-label">
            {t("settings.backupExportLabel")}
            <InfoTip text={t("settings.backupExportHint")} />
          </div>
          <div className="settings-storage-row">
            <button
              className="ui-btn"
              onClick={() => void handleExport()}
              disabled={exporting}
            >
              {exporting ? t("settings.backupExporting") : t("settings.backupExportAction")}
            </button>
            {exporting && (
              <button className="ui-btn" onClick={() => void handleCancelExport()}>
                {t("settings.backupCancelExport")}
              </button>
            )}
            {exporting && <span className="settings-storage-hint">{t("settings.backupProcessed", { count: exportProcessed })}</span>}
          </div>
          <div className="settings-storage-hint" style={{ display: "flex", alignItems: "center", gap: 6 }}>
            <Toggle
              checked={includeLibrary}
              onChange={setIncludeLibrary}
              disabled={exporting}
              ariaLabel={t("settings.backupIncludeLibrary")}
            />
            <span>{t("settings.backupIncludeLibrary")}</span>
          </div>
          <div className="settings-row-label">
            {t("settings.backupPasswordLabel")}
            <InfoTip text={t("settings.backupPasswordHint")} />
          </div>
          <input
            className="settings-input"
            type="password"
            value={exportPasswordDraft ?? backupPassword}
            placeholder={t("settings.backupPasswordPlaceholder")}
            autoComplete="new-password"
            onChange={(e) => setExportPasswordDraft(e.target.value)}
            onBlur={commitExportPassword}
            onKeyDown={(e) => {
              if (e.key === "Enter") commitExportPassword();
            }}
          />
        </div>

        <div className="settings-row vertical">
          <div className="settings-row-label">
            {t("settings.backupImportLabel")}
            <InfoTip text={t("settings.backupImportHint")} />
          </div>
          <div className="settings-storage-row">
            <button
              className="ui-btn"
              onClick={() => void handlePickBackup()}
              disabled={importing}
            >
              {t("settings.backupImportAction")}
            </button>
            {importing && (
              <span className="settings-storage-hint">{t("settings.backupProcessed", { count: importProcessed })}</span>
            )}
          </div>
        </div>

      <div className="settings-card">
        <div className="settings-row vertical">
          <div className="settings-row-label">
            {t("settings.backupAutoLabel")}
            <InfoTip text={t("settings.backupAutoHint")} />
          </div>
          <div className="settings-storage-hint" style={{ display: "flex", alignItems: "center", gap: 6 }}>
            <Toggle
              checked={autoBackupEnabled}
              onChange={(next) => void handleToggleAuto(next)}
              disabled={autoRunning}
              ariaLabel={t("settings.backupAutoSwitch")}
            />
            <span>{t("settings.backupAutoSwitch")}</span>
          </div>
          <div className="settings-storage-row">
            <span className="settings-storage-path">{autoBackupDir || t("settings.backupAutoNoDir")}</span>
            <button className="ui-btn" onClick={() => void handlePickAutoDir()} disabled={autoRunning}>
              {t("settings.backupAutoPickDir")}
            </button>
            <button
              className="ui-btn"
              onClick={() => void handleOpenAutoDir()}
              disabled={autoRunning || !autoBackupDir}
            >
              {t("settings.backupAutoOpenDir")}
            </button>
          </div>
          <div className="settings-storage-row">
            <span className="settings-storage-hint">{t("settings.backupAutoKeep")}</span>
            <IosSelect
              value={String(autoBackupKeepCount)}
              options={AUTO_BACKUP_KEEP_OPTIONS.map((n) => ({ value: String(n), label: String(n) }))}
              onChange={(value) => void setAutoBackupKeepCount(Number(value))}
              disabled={autoRunning}
            />
          </div>
          <div className="settings-storage-hint">
            {t("settings.backupAutoLast")}
            {autoLastAtMs ? new Date(autoLastAtMs).toLocaleString() : t("settings.backupAutoNever")}
          </div>
          <div className="settings-storage-row">
            <button
              className="ui-btn"
              onClick={() => void handleRunAutoNow()}
              disabled={autoRunning || !autoBackupDir}
            >
              {autoRunning ? t("settings.backupAutoRunning") : t("settings.backupAutoRunNow")}
            </button>
          </div>
        </div>
      </div>

      {needRestart && (
          <div className="settings-restart-hint">
            <span>{t("settings.restartHint")}</span>
            <button className="settings-restart-btn" onClick={() => relaunch()}>
              {t("settings.restartNow")}
            </button>
          </div>
        )}

        {/* 导入后一致性巡检（后端只读核对）：缺失记录的清单在源头如实
            告知——脱节不再静默留给日后删除/恢复时才暴露。 */}
        {missingFilesCount !== null && missingFilesCount > 0 && (
          <div className="settings-restart-hint" role="alert">
            <span>{t("settings.backupMissingFilesHint", { count: missingFilesCount })}</span>
          </div>
        )}
      </div>

      {pendingEncryptedZip !== null && (
        <div className="settings-card">
          <div className="settings-row vertical">
            <div className="settings-row-label">{t("settings.backupImportPasswordTitle")}</div>
            <input
              className="settings-input"
              type="password"
              value={importPassword}
              placeholder={t("settings.backupImportPasswordPlaceholder")}
              autoFocus
              onChange={(e) => setImportPassword(e.target.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter") void handleDecryptPreview();
              }}
            />
            <div className="settings-storage-row">
              <button className="ui-btn" onClick={() => void handleDecryptPreview()}>
                {t("settings.backupImportPasswordRetry")}
              </button>
              <button className="ui-btn" onClick={() => setPendingEncryptedZip(null)}>
                {t("common.cancel")}
              </button>
            </div>
          </div>
        </div>
      )}

      {selection !== null && (
        <div className="settings-card">
          <div className="settings-row vertical">
            <div className="settings-row-label">{t("settings.backupSummaryTitle")}</div>
            <div className="settings-storage-hint">
              {t("settings.backupSummaryVersion")}: {selection.manifest.app_version} ·{" "}
              {new Date(selection.manifest.exported_at).toLocaleString()}
            </div>
            <div className="settings-storage-hint">{summary(selection.manifest)}</div>
            {selection.manifest.includes_library && (
              <>
                <div className="settings-row-label" style={{ marginTop: 8 }}>
                  {t("settings.backupLibraryTarget")}
                </div>
                <div className="settings-storage-row">
                  <span className="settings-storage-path">{selection.libraryTarget}</span>
                  <button className="ui-btn" onClick={() => void handlePickLibraryTarget()}>
                    {t("settings.changeFolder")}
                  </button>
                </div>
              </>
            )}
            <div className="settings-storage-hint">{t("settings.backupImportCoverWarn")}</div>
            <div className="settings-storage-row">
              <button
                className="ui-btn"
                onClick={() => void handleImport()}
                disabled={importing}
              >
                {importing ? t("settings.backupImporting") : t("settings.backupStartImport")}
              </button>
              <button
                className="ui-btn"
                onClick={() => setSelection(null)}
                disabled={importing}
              >
                {t("common.cancel")}
              </button>
            </div>
          </div>
        </div>
      )}

      {error && (
        <div className="settings-restart-hint">
          <span>{error}</span>
        </div>
      )}
    </div>
  );
}
