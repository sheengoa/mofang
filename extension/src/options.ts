//! 选项页：配对码解码保存 + 连接自检。文案走 chrome.i18n（zh_CN/en）。

import { decodePairingCode } from "./lib/pairing.ts";
import { loadSettings, saveSettings } from "./lib/settings.ts";
import { ping } from "./lib/api.ts";

const statusEl = document.getElementById("status") as HTMLSpanElement;
const codeEl = document.getElementById("code") as HTMLInputElement;

const ZH_FALLBACK: Record<string, string> = {
  optionsSavedChecking: "已保存，正在自检…",
  optionsNotPaired: "尚未配对",
  optionsBadCode: "配对码无效，请检查后重试",
  optionsPairedPlaceholder: "已配对，可粘贴新码更换",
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

async function selfCheck(): Promise<boolean> {
  const settings = await loadSettings();
  if (!settings.token) {
    setStatus(t("optionsNotPaired"), "err");
    return false;
  }
  try {
    const result = await ping(settings.port, settings.token);
    setStatus(t("statusConnectedVer", result.version), "ok");
    return true;
  } catch (error) {
    setStatus(error instanceof Error ? error.message : t("popupCannotConnect"), "err");
    return false;
  }
}

// 文案回填（HTML 里预置中文兜底）。
void (() => {
  document.getElementById("pageTitle")!.textContent = t("extName") + " · " + t("optionsTitle");
  document.getElementById("pageHeading")!.textContent = t("optionsHeading");
  document.getElementById("codeLabel")!.textContent = t("pairingCodeLabel");
  document.getElementById("save")!.textContent = t("optionsSave");
  document.getElementById("check")!.textContent = t("optionsCheck");
  document.getElementById("hintPairing")!.textContent = t("optionsHint");
  document.getElementById("hintSecurity")!.textContent = t("optionsSecurity");
})();

void (async () => {
  const settings = await loadSettings();
  if (settings.token) {
    const port36 = settings.port.toString(36).toUpperCase().padStart(4, "0");
    codeEl.placeholder = `MFBX-${port36}-…${t("optionsPairedPlaceholder")}`;
    void selfCheck();
  }
})();

document.getElementById("save")!.addEventListener("click", () => {
  try {
    const pairing = decodePairingCode(codeEl.value);
    void (async () => {
      await saveSettings(pairing);
      setStatus(t("optionsSavedChecking"));
      await selfCheck();
    })();
  } catch {
    // decodePairingCode 的异常文案是库内中文（格式/端口/内容细分），界面
    // 统一给本地化提示即可，细节可看输入本身。
    setStatus(t("optionsBadCode"), "err");
  }
});

document.getElementById("check")!.addEventListener("click", () => {
  void selfCheck();
});
