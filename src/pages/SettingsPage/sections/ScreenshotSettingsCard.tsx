// 截图与贴图卡（设置 → 采集）：默认动作 + 默认分组 + 贴图不透明度。
// （快捷键在「快捷键」独立页统一录制；本卡只管截图会话的行为参数。）
// 自持久化卡（无保存条）：每项改动即时落库——动作/分组/不透明度直接
// set_setting（Rust 读取侧带缺省值，改动即时生效于下一次截图会话/贴图窗）。
import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { Segmented } from "../../../components/ui";
import IosSelect from "../../../components/ui/IosSelect";
import { flattenResourceFolders } from "../../../domain/groups";
import type { ResourceFolder } from "../../../types";

type DefaultAction = "save" | "copy" | "pin";

const ACTIONS: DefaultAction[] = ["save", "copy", "pin"];

const OPACITY_MIN = 20;
const OPACITY_MAX = 100;
const OPACITY_DEFAULT = 80;

export function ScreenshotSettingsCard() {
  const { t } = useTranslation();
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
      })
      .catch((e) => console.error("[screenshot] load settings failed:", e));
    invoke<ResourceFolder[]>("list_resource_groups")
      .then(setGroups)
      .catch((e) => console.error("[screenshot] load groups failed:", e));
  }, []);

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
    // list_resource_groups 的首节点是库根（name/path 为空），「未分组」
    // 已有专用选项，拍平前必须跳过库根——否则多出一行空白选项，且两个
    // value 同为空串会同时打勾（实机抓过）。
    ...flattenResourceFolders(groups.filter((folder) => folder.path !== "")).map((item) => ({
      value: item.folder.path,
      label: `${"　".repeat(item.depth)}${item.folder.name}`,
    })),
  ];

  return (
    <div className="settings-card">
      <div className="settings-card-subtitle">{t("settings.screenshotCard")}</div>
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
