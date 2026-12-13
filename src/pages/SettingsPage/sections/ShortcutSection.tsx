import { useTranslation } from "react-i18next";
import { InfoTip } from "../../../components/ui";

interface ShortcutSectionProps {
  localShortcutKey: string;
  recording: boolean;
  startRecording: () => void;
  stopRecording: () => void;
  localRadialShortcutKey: string;
  radialRecording: boolean;
  startRadialRecording: () => void;
  stopRadialRecording: () => void;
  localClipboardCreateShortcutKey: string;
  clipboardCreateRecording: boolean;
  startClipboardCreateRecording: () => void;
  stopClipboardCreateRecording: () => void;
  localScreenshotShortcutKey: string;
  screenshotRecording: boolean;
  startScreenshotRecording: () => void;
  stopScreenshotRecording: () => void;
}

export function ShortcutSection({
  localShortcutKey,
  recording,
  startRecording,
  stopRecording,
  localRadialShortcutKey,
  radialRecording,
  startRadialRecording,
  stopRadialRecording,
  localClipboardCreateShortcutKey,
  clipboardCreateRecording,
  startClipboardCreateRecording,
  stopClipboardCreateRecording,
  localScreenshotShortcutKey,
  screenshotRecording,
  startScreenshotRecording,
  stopScreenshotRecording,
}: ShortcutSectionProps) {
  const { t } = useTranslation();

  return (
    <div className="settings-section">
      <div className="settings-section-title">{t("settings.shortcut")}</div>
      <div className="settings-card">
        <div className="settings-row">
          <div className="settings-row-label">{t("settings.windowShortcut")}</div>
          <div className="shortcut-setting">
            <div className="shortcut-keyboard-row">
              <span className={`shortcut-display${recording ? " recording" : ""}`}>
                {recording ? t("settings.recording") : (localShortcutKey || t("settings.shortcutPlaceholder"))}
              </span>
              <button
                className="ui-btn"
                onClick={recording ? stopRecording : startRecording}
              >
                {recording ? t("settings.stopRecord") : t("settings.recordShortcut")}
              </button>
            </div>
          </div>
        </div>
        <div className="settings-row">
          <div className="settings-row-label">{t("settings.radialShortcut")}</div>
          <div className="shortcut-setting">
            <div className="shortcut-keyboard-row">
              <span className={`shortcut-display${radialRecording ? " recording" : ""}`}>
                {radialRecording ? t("settings.recording") : (localRadialShortcutKey || t("settings.shortcutPlaceholder"))}
              </span>
              <button
                className="ui-btn"
                onClick={radialRecording ? stopRadialRecording : startRadialRecording}
              >
                {radialRecording ? t("settings.stopRecord") : t("settings.recordShortcut")}
              </button>
            </div>
          </div>
        </div>
        <div className="settings-row">
          <div className="settings-row-label">{t("settings.clipboardCreateShortcut")}</div>
          <div className="shortcut-setting">
            <div className="shortcut-keyboard-row">
              <span className={`shortcut-display${clipboardCreateRecording ? " recording" : ""}`}>
                {clipboardCreateRecording ? t("settings.recording") : (localClipboardCreateShortcutKey || t("settings.shortcutPlaceholder"))}
              </span>
              <button
                className="ui-btn"
                onClick={clipboardCreateRecording ? stopClipboardCreateRecording : startClipboardCreateRecording}
              >
                {clipboardCreateRecording ? t("settings.stopRecord") : t("settings.recordShortcut")}
              </button>
            </div>
          </div>
        </div>
        <div className="settings-row">
          <div className="settings-row-label">
            {t("settings.screenshotHotkey")}
            <InfoTip text={t("settings.screenshotHint")} />
          </div>
          <div className="shortcut-setting">
            <div className="shortcut-keyboard-row">
              <span className={`shortcut-display${screenshotRecording ? " recording" : ""}`}>
                {screenshotRecording ? t("settings.recording") : (localScreenshotShortcutKey || t("settings.shortcutPlaceholder"))}
              </span>
              <button
                className="ui-btn"
                onClick={screenshotRecording ? stopScreenshotRecording : startScreenshotRecording}
              >
                {screenshotRecording ? t("settings.stopRecord") : t("settings.recordShortcut")}
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
}
