//! 选项页：配对码解码保存 + 连接自检。

import { decodePairingCode } from "./lib/pairing.ts";
import { loadSettings, saveSettings } from "./lib/settings.ts";
import { ping } from "./lib/api.ts";

const statusEl = document.getElementById("status") as HTMLSpanElement;
const codeEl = document.getElementById("code") as HTMLInputElement;

function setStatus(text: string, kind = "") {
  statusEl.textContent = text;
  statusEl.className = `status ${kind}`;
}

async function selfCheck(): Promise<boolean> {
  const settings = await loadSettings();
  if (!settings.token) {
    setStatus("尚未配对", "err");
    return false;
  }
  try {
    const result = await ping(settings.port, settings.token);
    setStatus(`已连通 · v${result.version}`, "ok");
    return true;
  } catch (error) {
    setStatus(error instanceof Error ? error.message : "连接失败", "err");
    return false;
  }
}

void (async () => {
  const settings = await loadSettings();
  if (settings.token) {
    const port36 = settings.port.toString(36).toUpperCase().padStart(4, "0");
    codeEl.placeholder = `MFBX-${port36}-…（已配对，可粘贴新码更换）`;
    void selfCheck();
  }
})();

document.getElementById("save")!.addEventListener("click", () => {
  try {
    const pairing = decodePairingCode(codeEl.value);
    void (async () => {
      await saveSettings(pairing);
      setStatus("已保存，正在自检…");
      await selfCheck();
    })();
  } catch (error) {
    setStatus(error instanceof Error ? error.message : "配对码无效", "err");
  }
});

document.getElementById("check")!.addEventListener("click", () => {
  void selfCheck();
});
