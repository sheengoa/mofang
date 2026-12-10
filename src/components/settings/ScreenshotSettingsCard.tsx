// 截图与贴图卡（设置 → 采集）：快捷键录制 + 默认动作 + 默认分组 +
// 贴图不透明度。自持久化卡（无保存条）：每项改动即时落库——快捷键经
// update_screenshot_shortcut 先注册成功才写设置（失败回滚显示，与主
// 保存条同语义）；动作/分组/不透明度直接 set_setting（Rust 读取侧带
// 缺省值，改动即时生效于下一次截图会话/贴图窗）。
import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { InfoTip, Segmented } from "../ui";
import IosSelect from "../ui/IosSelect";
import { flattenResourceFolders } from "../../domain/groups";
import type { ResourceFolder } from "../../types";
import { useShortcutRecording } from "./useShortcutRecording";

type DefaultAction = "save" | "copy" | "pin";

const ACTIONS: DefaultAction[] = ["save", "copy", "pin"];

const OPACITY_MIN = 20;
const OPACITY_MAX = 100;
const OPACITY_DEFAULT = 80;

export function ScreenshotSettingsCard() {
  const { t } = useTranslation();
  const shortcut = useShortcutRecording();
  // 已落库快捷键的镜像 ref：录制完成后的即时落库只处理「新值 ≠ 已落库值」。
  const appliedShortcutRef = useRef("");
  const [shortcutError, setShortcutError] = useState(false);
  const [groups, setGroups] = useState<ResourceFolder[]>([]);
  const [defaultAction, setDefaultAction] = useState<DefaultAction>("save");
  const [defaultGroup, setDefaultGroup] = useState("");
  const [pinOpacity, setPinOpacity] = useState(OPACITY_DEFAULT);

  useEffect(() => {
    invoke<Record<string, string>>("list_all_settings")
      .then((settings) => {
        const action = settings.screenshot_default_action as DefaultAction | undefined;
        if (action && ACTIONS.includes(action)) setDefaultAction(action);
        setDefaultGroup(settings.screenshot_default_group ?? "");
        const opacity = Number.parseInt(settings.screenshot_pin_opacity || "", 10);
        if (Number.isFinite(opacity)) {
          setPinOpacity(Math.min(OPACITY_MAX, Math.max(OPACITY_MIN, opacity)));
        }
        const key = settings.shortcut_screenshot ?? "";
        appliedShortcutRef.current = key;
        shortcut.setShortcut(key);
      })
      .catch((e) => console.error("[screenshot] load settings failed:", e));
    invoke<ResourceFolder[]>("list_resource_groups")
      .then(setGroups)
      .catch((e) => console.error("[screenshot] load groups failed:", e));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // 快捷键：hook 录到新组合后立即注册（成功才落库，失败回滚显示）。
  useEffect(() => {
    const next = shortcut.shortcut;
    if (!next || next === appliedShortcutRef.current) return;
    const oldKey = appliedShortcutRef.current;
    appliedShortcutRef.current = next;
    invoke("update_screenshot_shortcut", { oldShortcut: oldKey, newShortcut: next })
      .then(() => invoke("set_setting", { key: "shortcut_screenshot", value: next }))
      .catch((e) => {
        console.error("[screenshot] update shortcut failed:", e);
        setShortcutError(true);
        appliedShortcutRef.current = oldKey;
        shortcut.setShortcut(oldKey);
        window.setTimeout(() => setShortcutError(false), 2400);
      });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [shortcut.shortcut]);

  const changeAction = (value: DefaultAction) => {
    setDefaultAction(value);
    invoke("set_setting", { key: "screenshot_default_action", value }).catch((e) =>
      console.error("[screenshot] save default action failed:", e),
    );
  };

  const changeGroup = (value: string) => {
    setDefaultGroup(value);
    invoke("set_setting", { key: "screenshot_default_group", value }).catch((e) =>
      console.error("[screenshot] save default group failed:", e),
    );
  };

  const changeOpacity = (value: number) => {
    setPinOpacity(value);
    invoke("set_setting", { key: "screenshot_pin_opacity", value: String(value) }).catch((e) =>
      console.error("[screenshot] save pin opacity failed:", e),
    );
  };

  const groupOptions = [
    { value: "", label: t("screenshot.ungrouped") },
    ...flattenResourceFolders(groups).map((item) => ({
      value: item.folder.path,
      label: `${"　".repeat(item.depth)}${item.folder.name}`,
    })),
  ];

  return (
    <div className="settings-card">
      <div className="settings-card-subtitle">{t("settings.screenshotCard")}</div>
      <div className="settings-row">
        <div className="settings-row-label">
          {t("settings.screenshotHotkey")}
          <InfoTip text={t("settings.screenshotHint")} />
        </div>
        <div className="shortcut-keyboard-row">
          <span className={`shortcut-display${shortcut.recording ? " recording" : ""}`}>
            {shortcut.recording
              ? t("settings.recording")
              : shortcut.shortcut || t("settings.shortcutPlaceholder")}
          </span>
          <button
            type="button"
            className="ui-btn"
            onClick={shortcut.recording ? shortcut.stopRecording : shortcut.startRecording}
          >
            {shortcut.recording ? t("settings.stopRecord") : t("settings.recordShortcut")}
          </button>
        </div>
      </div>
      {shortcutError && (
        <div className="ui-error" role="alert">
          {t("settings.shortcutRegistrationFailed")}
        </div>
      )}
      <div className="settings-row">
        <div className="settings-row-label">{t("settings.screenshotDefaultAction")}</div>
        <Segmented
          value={defaultAction}
          ariaLabel={t("settings.screenshotDefaultAction")}
          options={ACTIONS.map((key) => ({
            value: key,
            label: t(`settings.screenshotAction.${key}`),
          }))}
          onChange={changeAction}
        />
      </div>
      <div className="settings-row">
        <div className="settings-row-label">{t("settings.screenshotDefaultGroup")}</div>
        <IosSelect
          value={defaultGroup}
          options={groupOptions}
          placeholder={t("screenshot.ungrouped")}
          onChange={changeGroup}
        />
      </div>
      <div className="settings-row">
        <div className="settings-row-label">{t("settings.screenshotPinOpacity")}</div>
        <div className="radial-scale-control">
          <input
            type="range"
            className="ui-slider"
            min={OPACITY_MIN}
            max={OPACITY_MAX}
            step={5}
            value={pinOpacity}
            aria-label={t("settings.screenshotPinOpacity")}
            onChange={(e) => changeOpacity(Number(e.target.value))}
          />
          <span className="radial-scale-value">{pinOpacity}%</span>
        </div>
      </div>
    </div>
  );
}
