//! 选项页：自动连接状态与自检。配对已全自动——自检走 hello 握手（免口
//! 令，应用侧有扩展上下文来源门禁）拿端口+口令落库，与 background 的
//! autoPair 同一口径；失败提示确认应用已启动。文案走 chrome.i18n。

import { hello, ping, CollectApiError } from "./lib/api.ts";
import { loadSettings, saveSettings, DEFAULT_SETTINGS } from "./lib/settings.ts";

const statusEl = document.getElementById("status") as HTMLSpanElement;
const checkEl = document.getElementById("check") as HTMLButtonElement;

const ZH_FALLBACK: Record<string, string> = {
  optionsChecking: "自检中…",
  optionsNotConnected: "未连接（确认墨坊应用已启动）",
};
const t = (name: string, substitution?: string) => {
  const localized = chrome.i18n.getMessage(name, substitution ? [substitution] : undefined);
  if (localized) return localized;
  const base = ZH_FALLBACK[name];
  return base ?? name;
};

function setStatus(text: string, kind = "") {
  statusEl.textContent = text;
  statusEl.className = `status ${kind}`;
}

/** 自检 = 先按已存口令 ping；连不上/口令失效时 hello 重握手再 ping
 * （与 background 的 withAutoPair 同口径：端口更换、口令轮换都自愈）。 */
async function selfCheck(): Promise<void> {
  checkEl.disabled = true;
  setStatus(t("optionsChecking"));
  try {
    const settings = await loadSettings();
    try {
      const result = await ping(settings.port, settings.token);
      setStatus(t("statusConnectedVer", result.version), "ok");
      return;
    } catch (error) {
      // 连不上（0）/口令失效（403）可重握手；其余错误原样抛出展示。
      if (!(error instanceof CollectApiError) || (error.status !== 0 && error.status !== 403)) {
        throw error;
      }
    }
    // 重握手：默认端口（应用侧端口固定 52780，改过端口属特殊环境）。
    const found = await hello(DEFAULT_SETTINGS.port).catch(() => null);
    if (found?.token) {
      await saveSettings({ port: found.port, token: found.token });
      const result = await ping(found.port, found.token);
      setStatus(t("statusConnectedVer", result.version), "ok");
      return;
    }
    setStatus(t("optionsNotConnected"), "err");
  } catch (error) {
    setStatus(error instanceof Error && error.message ? error.message : t("optionsNotConnected"), "err");
  } finally {
    checkEl.disabled = false;
  }
}

// 文案回填（HTML 里预置中文兜底）。
void (() => {
  document.getElementById("pageTitle")!.textContent = t("extName") + " · " + t("optionsTitle");
  document.getElementById("pageHeading")!.textContent = t("optionsHeading");
  document.getElementById("autoLabel")!.textContent = t("optionsAutoLabel");
  document.getElementById("check")!.textContent = t("optionsCheck");
  document.getElementById("hintAuto")!.textContent = t("optionsAutoHint");
})();

document.getElementById("check")!.addEventListener("click", () => {
  void selfCheck();
});

void selfCheck();
