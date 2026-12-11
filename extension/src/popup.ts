//! 弹窗：品牌头 + 状态 / 采集本页媒体（带媒体计数）/ 默认分组 / 最近采集。
//! 文案全部走 chrome.i18n（_locales zh_CN/en），跟随浏览器语言。

import { flattenGroups } from "./lib/api.ts";
import { loadSettings, saveSettings } from "./lib/settings.ts";
import type { CollectTaskInfo, GroupNode } from "./lib/types.ts";

interface RuntimeResult {
  ok: boolean;
  groups?: GroupNode[];
  tasks?: CollectTaskInfo[];
  version?: string;
  error?: string;
}

const t = (name: string, substitution?: string) => chrome.i18n.getMessage(name, substitution ? [substitution] : undefined);

async function sendMessage(body: Record<string, unknown>): Promise<RuntimeResult> {
  return (await chrome.runtime.sendMessage(body)) as RuntimeResult;
}

function renderStatus(ok: boolean, version?: string) {
  const dot = document.getElementById("dot")!;
  const text = document.getElementById("statusText")!;
  dot.classList.toggle("on", ok);
  dot.classList.toggle("err", !ok);
  text.textContent = ok
    ? (version ? t("statusConnectedVer", version) : t("popupConnected"))
    : t("popupNotConnected");
}

function renderGroups(groups: GroupNode[], selected: string) {
  const select = document.getElementById("group") as HTMLSelectElement;
  select.innerHTML = "";
  for (const option of flattenGroups(groups)) {
    const item = document.createElement("option");
    item.value = option.path;
    item.textContent = option.label;
    if (option.path === selected) item.selected = true;
    select.appendChild(item);
  }
  select.addEventListener("change", () => {
    void saveSettings({ defaultGroup: select.value });
  });
}

const STATE_GLYPH: Record<string, string> = { done: "✓", running: "…", failed: "✕" };

function renderTasks(tasks: CollectTaskInfo[]) {
  const list = document.getElementById("list")!;
  list.innerHTML = "";
  if (!tasks.length) {
    list.innerHTML = `<div class="empty">${t("recentEmpty")}</div>`;
    return;
  }
  for (const task of tasks.slice(0, 5)) {
    const row = document.createElement("div");
    row.className = "item";
    const icon = document.createElement("span");
    icon.className = `sicon ${task.state}`;
    icon.textContent = STATE_GLYPH[task.state] ?? "…";
    const info = document.createElement("div");
    info.className = "info";
    const name = document.createElement("div");
    name.className = "name";
    name.textContent = task.filename;
    name.title = task.resultPath || task.filename;
    const sub = document.createElement("div");
    sub.className = "sub";
    sub.textContent = task.state === "failed"
      ? task.error.slice(0, 48)
      : [task.group || t("ungrouped"), task.phase].filter(Boolean).join(" · ");
    info.append(name, sub);
    row.append(icon, info);
    list.appendChild(row);
  }
}

function setFeedback(text: string, ok: boolean) {
  const feedback = document.getElementById("feedback")!;
  if (!text) {
    // 空文案整行隐藏（:empty 需要 0 子节点），不留孤儿圆点
    feedback.innerHTML = "";
    feedback.className = "feedback";
    return;
  }
  const dot = document.createElement("span");
  dot.className = "fdot";
  feedback.append(dot, document.createTextNode(text));
  feedback.className = `feedback ${ok ? "ok" : "err"}`;
}

/** 采集按钮四态：不可用页面 / 无媒体 / 可用（带计数）/ 提交中。 */
function setCollectState(state: "unsupported" | "empty" | "ready" | "busy", count?: { images: number; videos: number }) {
  const button = document.getElementById("collectPage") as HTMLButtonElement;
  const label = document.getElementById("collectLabel")!;
  const chip = document.getElementById("mediaCount")!;
  button.classList.toggle("disabled", state !== "ready");
  button.disabled = state !== "ready";
  if (state === "unsupported") {
    label.textContent = t("popupCollectButton");
    chip.hidden = true;
    setFeedback(t("popupUnsupported"), false);
  } else if (state === "empty") {
    label.textContent = t("popupNoMedia");
    chip.hidden = true;
    setFeedback("", true);
  } else if (state === "ready") {
    label.textContent = t("popupCollectButton");
    const total = (count?.images ?? 0) + (count?.videos ?? 0);
    chip.textContent = String(total);
    chip.hidden = total === 0;
    setFeedback("", true);
  }
}

document.getElementById("collectPage")!.addEventListener("click", () => {
  void (async () => {
    const button = document.getElementById("collectPage") as HTMLButtonElement;
    button.disabled = true;
    try {
      const [tab] = (await chrome.tabs.query({ active: true, currentWindow: true })) as { id?: number }[];
      if (!tab?.id) {
        setFeedback(t("popupNoTab"), false);
        return;
      }
      let result: { ok: boolean; filename?: string; error?: string };
      try {
        result = (await chrome.tabs.sendMessage(tab.id, { type: "collect-active" })) as {
          ok: boolean;
          filename?: string;
          error?: string;
        };
      } catch {
        setFeedback(t("popupUnsupported"), false);
        return;
      }
      if (result.ok) {
        setFeedback(t("feedbackSubmitted", result.filename ?? ""), true);
        const recent = await sendMessage({ type: "recent" });
        if (recent.ok && recent.tasks) renderTasks(recent.tasks);
      } else {
        setFeedback(result.error ?? t("toastFail"), false);
      }
    } finally {
      button.disabled = false;
      void refreshCollectState();
    }
  })();
});

/** 活动标签页的可采集媒体计数：内容脚本活着才显示按钮可用态与计数。 */
async function refreshCollectState(): Promise<void> {
  const [tab] = (await chrome.tabs.query({ active: true, currentWindow: true })) as { id?: number }[];
  if (!tab?.id) {
    setCollectState("unsupported");
    return;
  }
  try {
    const result = (await chrome.tabs.sendMessage(tab.id, { type: "count-media" }).then((r) => r as {
      ok: boolean;
      images?: number;
      videos?: number;
    }));
    if (result?.ok && (result.images ?? 0) + (result.videos ?? 0) > 0) {
      setCollectState("ready", { images: result.images ?? 0, videos: result.videos ?? 0 });
    } else {
      setCollectState("empty");
    }
  } catch {
    setCollectState("unsupported");
  }
}

void (async () => {
  // i18n 文案回填（HTML 里预置中文兜底，避免闪烁）。
  document.getElementById("extName")!.textContent = t("extName");
  document.getElementById("groupLabel")!.textContent = t("groupLabel");
  document.getElementById("recentLabel")!.textContent = t("recentLabel");
  document.getElementById("pairingText")!.textContent = t("pairingSettings");
  document.getElementById("collectLabel")!.textContent = t("popupCollectButton");
  document.getElementById("statusText")!.textContent = t("popupConnecting");

  const settings = await loadSettings();
  document.getElementById("optionsLink")!.addEventListener("click", (event) => {
    event.preventDefault();
    void chrome.runtime.openOptionsPage();
  });

  // SW 冷启动首条消息偶发丢答/挂死（storage 拒绝时旧版后台不回包）：
  // 3 秒超时兜底 + 450ms 后补一针，UI 永远不会停在「连接中」。
  const withTimeout = async <T>(promise: Promise<T>, ms: number, fallback: T): Promise<T> => {
    let timer = 0;
    const timeout = new Promise<T>((resolve) => { timer = window.setTimeout(() => resolve(fallback), ms); });
    const result = await Promise.race([promise, timeout]);
    window.clearTimeout(timer);
    return result;
  };
  let ping = await withTimeout(sendMessage({ type: "ping" }), 3000, { ok: false });
  if (!ping.ok) {
    await new Promise((resolve) => setTimeout(resolve, 450));
    ping = await withTimeout(sendMessage({ type: "ping" }), 3000, { ok: false });
  }
  renderStatus(ping.ok, ping.version);
  if (!ping.ok) {
    document.getElementById("list")!.innerHTML = `<div class="empty">${t("popupCannotConnect")}</div>`;
    setCollectState("unsupported");
    return;
  }
  document.getElementById("verText")!.textContent = ping.version ? `v${ping.version}` : "";

  const groups = await sendMessage({ type: "groups" });
  if (groups.ok && groups.groups) renderGroups(groups.groups, settings.defaultGroup);

  const recent = await sendMessage({ type: "recent" });
  if (recent.ok && recent.tasks) renderTasks(recent.tasks);

  void refreshCollectState();
  // 弹窗重新可见时重查一次（活动标签可能已切换）。真实工具栏弹窗每次
  // 打开都会走 init，这里主要覆盖常驻调试页等边缘形态。
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") void refreshCollectState();
  });
})();
