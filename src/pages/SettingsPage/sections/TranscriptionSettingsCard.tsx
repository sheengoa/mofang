// 语音转文字检索设置卡（2026-12-04）：开关（默认关——先有模型才有
// 意义）、语言、模型目录（状态 + 一键下载 + 进度 + 取消）。与 OCR 行
// 同区（StorageSection 内第二张卡），本地 whisper 零上传口径与 OCR
// InfoTip 文案对齐。下载进度经 transcription-download-progress 事件，
// 终态以 transcription_model_download 命令返回为准（事件只做进度条）。
import { useCallback, useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useTranslation } from "react-i18next";
import { useSettingsStore } from "../../../stores/settingsStore";
import { InfoTip, IosSelect, Segmented, Toggle } from "../../../components/ui";

interface TranscribeModelStatus {
  id: string;
  file: string;
  sizeBytes: number;
  downloaded: boolean;
  bytes: number;
}

interface TranscriptionStatus {
  models: TranscribeModelStatus[];
  activeModel: string;
  activeAvailable: boolean;
  modelDir: string;
}

interface DownloadProgress {
  requestId: string;
  modelId: string;
  received: number;
  total: number;
}

const LANGUAGE_OPTIONS = [
  { value: "auto", labelKey: "settings.transcriptionLangAuto" },
  { value: "zh", labelKey: "settings.transcriptionLangZh" },
  { value: "en", labelKey: "settings.transcriptionLangEn" },
  { value: "ja", labelKey: "settings.transcriptionLangJa" },
  { value: "ko", labelKey: "settings.transcriptionLangKo" },
  { value: "ru", labelKey: "settings.transcriptionLangRu" },
  { value: "es", labelKey: "settings.transcriptionLangEs" },
  { value: "fr", labelKey: "settings.transcriptionLangFr" },
  { value: "de", labelKey: "settings.transcriptionLangDe" },
];

const formatMB = (bytes: number) => `${Math.round(bytes / (1024 * 1024))}MB`;

const genRequestId = () =>
  typeof crypto !== "undefined" && "randomUUID" in crypto
    ? crypto.randomUUID()
    : `dl-${Date.now()}-${Math.random().toString(36).slice(2)}`;

export function TranscriptionSettingsCard() {
  const { t } = useTranslation();
  const enabled = useSettingsStore((s) => s.transcriptionEnabled);
  const setEnabled = useSettingsStore((s) => s.setTranscriptionEnabled);
  const language = useSettingsStore((s) => s.transcriptionLanguage);
  const setLanguage = useSettingsStore((s) => s.setTranscriptionLanguage);
  const model = useSettingsStore((s) => s.transcriptionModel);
  const setModel = useSettingsStore((s) => s.setTranscriptionModel);
  const [status, setStatus] = useState<TranscriptionStatus | null>(null);
  const [progress, setProgress] = useState<DownloadProgress | null>(null);
  const [error, setError] = useState<string | null>(null);

  const refresh = useCallback(async () => {
    try {
      setStatus(await invoke<TranscriptionStatus>("transcription_model_status"));
    } catch (e) {
      // 浏览器 mock 未实现命令时静默（mock 下走 commandsClipboard 兜底，
      // 真机失败也只影响本卡状态行，不打断设置页）。
      console.error("Failed to load transcription model status:", e);
    }
  }, []);

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // 下载进度事件：requestId 过滤（只认本次下载），终态由命令返回落定。
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    void listen<{ requestId: string; modelId: string; received: number; total: number }>(
      "transcription-download-progress",
      (event) => {
        setProgress((prev) =>
          prev && prev.requestId === event.payload.requestId
            ? { ...prev, received: event.payload.received, total: event.payload.total }
            : prev,
        );
      },
    ).then((u) => {
      if (disposed) u();
      else unlisten = u;
    });
    return () => {
      disposed = true;
      void unlisten?.();
    };
  }, []);

  const downloading = progress !== null;

  const startDownload = async () => {
    if (downloading) return;
    setError(null);
    const requestId = genRequestId();
    setProgress({ requestId, modelId: model, received: 0, total: 0 });
    try {
      await invoke("transcription_model_download", { modelId: model, requestId });
      // 下载成功即清掉进行期间可能留下的提示（如「取消失败」），不让过期
      // 文案和已完成的下载并存。
      setError(null);
    } catch (e) {
      setError(typeof e === "string" ? e : String(e));
    } finally {
      setProgress(null);
      void refresh();
    }
  };

  const cancelDownload = () => {
    if (!progress) return;
    // 取消失败时下载继续跑：沿用本卡 error 行反馈一次（进度条仍在，
    // 用户可再点取消或等命令终态），不能静默吞掉。
    void invoke("transcription_cancel_download", { requestId: progress.requestId }).catch(
      (e) => setError(typeof e === "string" ? e : String(e)),
    );
  };

  const activeModel = status?.models.find((m) => m.id === model);
  const percent =
    progress && progress.total > 0 ? Math.min(100, Math.round((progress.received / progress.total) * 100)) : null;

  return (
    <div className="settings-card">
      <div className="settings-row">
        <div className="settings-row-label">
          {t("settings.transcriptionSearch")}
          <InfoTip text={t("settings.transcriptionSearchHint")} />
        </div>
        <Toggle
          checked={enabled}
          onChange={(next) => void setEnabled(next)}
          ariaLabel={t("settings.transcriptionSearch")}
        />
      </div>

      <div className="settings-row">
        <div className="settings-row-label">
          {t("settings.transcriptionLanguage")}
          <InfoTip text={t("settings.transcriptionLanguageHint")} />
        </div>
        <IosSelect
          value={language}
          options={LANGUAGE_OPTIONS.map(({ value, labelKey }) => ({ value, label: t(labelKey) }))}
          onChange={(next) => void setLanguage(next)}
        />
      </div>

      <div className="settings-row">
        <div className="settings-row-label">
          {t("settings.transcriptionModel")}
          <InfoTip text={t("settings.transcriptionModelHint")} />
        </div>
        <div className="settings-transcription-model">
          <Segmented
            value={model.startsWith("custom:") ? "" : model}
            options={(status?.models ?? []).map((m) => ({
              value: m.id,
              label: `${t(`settings.transcriptionModel_${m.id}`)} · ${formatMB(m.sizeBytes)}${m.downloaded ? " ✓" : ""}`,
            }))}
            onChange={(next) => {
              // 下载中禁切：切档会让进度行失配（progress.modelId ≠ model）
              // 且可能并发第二个下载——等完成/取消后再换。
              if (downloading) return;
              void setModel(next);
            }}
            ariaLabel={t("settings.transcriptionModel")}
          />
          {downloading && progress?.modelId === model ? (
            <div className="settings-transcription-progress" role="status">
              <div className="settings-transcription-progress-bar">
                <div
                  className="settings-transcription-progress-fill"
                  style={{ width: `${percent ?? 0}%` }}
                />
              </div>
              <span>
                {percent != null
                  ? t("settings.transcriptionDownloading", { percent })
                  : t("settings.transcriptionConnecting")}
              </span>
              <button type="button" className="ui-btn" onClick={cancelDownload}>
                {t("common.cancel")}
              </button>
            </div>
          ) : activeModel && !activeModel.downloaded ? (
            <button type="button" className="ui-btn" onClick={() => void startDownload()}>
              {t("settings.transcriptionDownload", { size: formatMB(activeModel.sizeBytes) })}
            </button>
          ) : (
            <span className="settings-transcription-ok">{t("settings.transcriptionReady")}</span>
          )}
        </div>
      </div>

      {status && !status.activeAvailable && enabled && (
        <div className="ui-error" role="alert">
          {t("settings.transcriptionModelMissing")}
        </div>
      )}
      {error && (
        <div className="ui-error" role="alert">
          {error}
        </div>
      )}
    </div>
  );
}
