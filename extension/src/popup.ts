//! 弹窗：连接状态 / 默认分组 / 最近采集。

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

async function sendMessage(body: Record<string, unknown>): Promise<RuntimeResult> {
  return (await chrome.runtime.sendMessage(body)) as RuntimeResult;
}

function renderStatus(ok: boolean, version?: string) {
  const dot = document.getElementById("dot")!;
  const text = document.getElementById("statusText")!;
  dot.classList.toggle("on", ok);
  text.textContent = ok ? `已连接${version ? ` · v${version}` : ""}` : "未连接";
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

function renderTasks(tasks: CollectTaskInfo[]) {
  const list = document.getElementById("list")!;
  list.innerHTML = "";
  if (!tasks.length) {
    list.innerHTML = `<div class="empty">还没有采集记录</div>`;
    return;
  }
  for (const task of tasks.slice(0, 5)) {
    const row = document.createElement("div");
    row.className = "item";
    const info = document.createElement("div");
    info.style.minWidth = "0";
    const name = document.createElement("div");
    name.className = "name";
    name.textContent = task.filename;
    const sub = document.createElement("div");
    sub.className = "sub";
    sub.textContent = task.state === "failed"
      ? task.error.slice(0, 40)
      : [task.group || "未分组", task.phase].filter(Boolean).join(" · ");
    info.append(name, sub);
    const state = document.createElement("span");
    state.className = `state ${task.state}`;
    state.textContent = task.state === "done" ? "✓" : task.state === "running" ? "…" : "✕";
    row.append(info, state);
    list.appendChild(row);
  }
}

void (async () => {
  const settings = await loadSettings();
  document.getElementById("optionsLink")!.addEventListener("click", (event) => {
    event.preventDefault();
    void chrome.runtime.openOptionsPage();
  });

  const ping = await sendMessage({ type: "ping" });
  renderStatus(ping.ok, ping.version);
  if (!ping.ok) {
    document.getElementById("list")!.innerHTML =
      `<div class="empty">连不上墨坊：请到「配对设置」完成配对</div>`;
    return;
  }

  const groups = await sendMessage({ type: "groups" });
  if (groups.ok && groups.groups) renderGroups(groups.groups, settings.defaultGroup);

  const recent = await sendMessage({ type: "recent" });
  if (recent.ok && recent.tasks) renderTasks(recent.tasks);
})();
