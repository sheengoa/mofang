//! 墨坊采集内容脚本：视频/图片元素悬停出「采集」双钮（Shadow DOM，不污染
//! 网页样式）。主徽（文件夹+存入线条图标）单击=快速采集到默认分组；上箭
//! 头=展开采集面板（文件名/分组/画质候选/复制到剪贴板）。blob:/MSE 视频
//! 经后台嗅探表反查真实地址。
//!
//! 本文件编译后是经典脚本（MV3 content_scripts 不支持 ES modules），因此
//! 不做任何值导入——需要的纯函数就地内联，类型导入编译期即擦除。

type MediaKind = "manifest" | "video" | "audio" | "image" | "other";

/** 共享形状的本地拷贝（本文件零导入约定）：`import type` 也会让 tsc 把
 * 文件判定为模块而在产物尾部追加 `export {};`——经典 content script
 * 加载到 ES module 语法即 SyntaxError，整段脚本不运行（悬停徽章全灭，
 * 实机抓过）。构建侧另有经典脚本守卫双保险。 */
type GroupNode = { name: string; path: string; count: number; children: GroupNode[] };
type SniffedCandidate = { url: string; mime?: string; size?: number; at: number };

function classifyMediaUrl(url: string): MediaKind {
  const bare = url.split(/[?#]/)[0] ?? url;
  const lower = bare.toLowerCase();
  const ends = (extensions: string[]) => extensions.some((extension) => lower.endsWith(extension));
  if (/^(data|blob):/i.test(url)) return "other";
  if (ends([".m3u8", ".m3u", ".mpd"])) return "manifest";
  if (ends([".mp4", ".webm", ".mkv", ".mov", ".m4v", ".flv", ".ts"])) return "video";
  if (ends([".mp3", ".m4a", ".aac", ".flac", ".ogg", ".opus", ".wav"])) return "audio";
  if (ends([".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif", ".bmp"])) return "image";
  if (/video\//i.test(url)) return "video";
  return "other";
}

interface RuntimeSubmitResult {
  ok: boolean;
  taskId?: string;
  path?: string;
  error?: string;
}

interface CandidatesResult {
  ok: boolean;
  candidates?: SniffedCandidate[];
  best?: string | null;
  error?: string;
}

interface GroupsResult {
  ok: boolean;
  groups?: GroupNode[];
  error?: string;
}

// ── Shadow DOM 骨架 ─────────────────────────────────────────────────────

const HOST_ID = "mofang-collect-host";

let shadow: ShadowRoot | null = null;
let badgeBox: HTMLDivElement | null = null;
let mainButton: HTMLButtonElement | null = null;
let expandButton: HTMLButtonElement | null = null;
let panel: HTMLDivElement | null = null;
let toast: HTMLDivElement | null = null;

let currentTarget: HTMLVideoElement | HTMLImageElement | null = null;
let badgeVisible = false;
let panelOpen = false;
let hideTimer: number | null = null;

const ICON_COLLECT = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"><path d="M4 17.5v-11A1.5 1.5 0 0 1 5.5 5h3.5a1.5 1.5 0 0 1 1.2.6l.9 1.2a1.5 1.5 0 0 0 1.2.6H18.5A1.5 1.5 0 0 1 20 8.9v8.6a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 17.5Z"/><path d="M12 11.5v4"/><path d="M10 13.5h4"/></svg>`;
const ICON_EXPAND = `<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"><polyline points="6 15 12 9 18 15"/></svg>`;

const SHADOW_CSS = `
:host { all: initial; }
* { box-sizing: border-box; margin: 0; padding: 0; font-family: "PingFang SC","Microsoft YaHei","Segoe UI",sans-serif; }
.mf-badge {
  width: 28px; height: 28px; border-radius: 50%;
  background: rgba(16,16,20,.72); color: rgba(255,255,255,.95);
  border: 1px solid rgba(255,255,255,.16);
  backdrop-filter: blur(10px); -webkit-backdrop-filter: blur(10px);
  display: none; align-items: center; justify-content: center;
  cursor: pointer; box-shadow: 0 2px 10px rgba(0,0,0,.35);
  transition: transform .15s cubic-bezier(.83,0,.17,1), background .15s;
  padding: 0; outline: none;
}
.mf-badge.show { display: inline-flex; }
.mf-badge svg { width: 16px; height: 16px; pointer-events: none; }
.mf-badge.small { width: 24px; height: 24px; }
.mf-badge.small svg { width: 13px; height: 13px; }
.mf-badge:hover { background: rgba(16,16,20,.9); transform: scale(1.08); }
.mf-badge:active { transform: scale(.94); }
.mf-panel {
  position: fixed; z-index: 2147483600; width: 262px;
  background: var(--mf-panel-bg, #fff); color: var(--mf-text, #1C1C1E);
  border: 1px solid var(--mf-sep, rgba(0,0,0,.08));
  border-radius: 12px; box-shadow: 0 10px 36px rgba(0,0,0,.45);
  padding: 10px; font-size: 12px; display: none;
}
.mf-panel.open { display: block; }
.mf-title { font-weight: 600; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; padding-bottom: 8px; border-bottom: 1px solid var(--mf-sep, rgba(0,0,0,.08)); }
.mf-row { display: flex; align-items: center; justify-content: space-between; margin-top: 8px; }
.mf-label { color: var(--mf-sub, #8E8E93); font-size: 11px; }
.mf-input, .mf-select {
  width: 100%; height: 30px; margin-top: 6px; border: none; outline: none;
  background: var(--mf-input, rgba(0,0,0,.04)); color: inherit;
  border-radius: 8px; padding: 0 9px; font-size: 12px;
}
.mf-chips { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 6px; }
.mf-chip {
  font-size: 10.5px; background: var(--mf-chip, rgba(0,0,0,.05)); color: var(--mf-sub, #8E8E93);
  border: none; border-radius: 6px; padding: 3px 8px; cursor: pointer;
}
.mf-chip.on { background: rgba(0,122,255,.12); color: #007AFF; font-weight: 600; }
.mf-check { display: flex; align-items: center; gap: 7px; margin-top: 9px; cursor: pointer; }
.mf-check input { accent-color: #007AFF; width: 14px; height: 14px; margin: 0; }
.mf-submit {
  margin-top: 10px; width: 100%; height: 30px; border: none; border-radius: 10px;
  background: var(--mf-btn, #fff); color: inherit; font-size: 12px; font-weight: 600;
  box-shadow: 0 1px 3px rgba(0,0,0,.06), 0 2px 10px rgba(0,0,0,.10), 0 0 0 .5px rgba(0,0,0,.04);
  cursor: pointer; display: flex; align-items: center; justify-content: center; gap: 6px;
}
.mf-submit svg { width: 13px; height: 13px; }
.mf-submit:hover { filter: brightness(.98); }
.mf-submit:disabled { opacity: .6; cursor: default; }
.mf-foot { margin-top: 7px; font-size: 10.5px; color: var(--mf-ter, #C7C7CC); text-align: center; }
.mf-toast {
  position: fixed; right: 18px; bottom: 18px; z-index: 2147483601;
  background: var(--mf-panel-bg, #fff); color: inherit;
  border: .5px solid var(--mf-sep, rgba(0,0,0,.08));
  border-radius: 12px; box-shadow: 0 6px 24px rgba(0,0,0,.22);
  padding: 10px 14px; font-size: 12.5px; display: none; align-items: center; gap: 8px;
  max-width: 320px;
}
.mf-toast .dot { width: 8px; height: 8px; border-radius: 50%; flex-shrink: 0; }
.mf-toast.ok .dot { background: #34C759; }
.mf-toast.err .dot { background: #FF3B30; }
`;

function applyThemeColors() {
  if (!shadow) return;
  const dark = window.matchMedia("(prefers-color-scheme: dark)").matches;
  const style = dark
    ? `--mf-panel-bg:#1E1E1E;--mf-text:#FFFFFF;--mf-sub:#A1A1A6;--mf-ter:#6e6e73;--mf-sep:rgba(255,255,255,.08);--mf-input:rgba(255,255,255,.06);--mf-chip:rgba(255,255,255,.08);--mf-btn:rgba(255,255,255,.14);`
    : `--mf-panel-bg:#FFFFFF;--mf-text:#1C1C1E;--mf-sub:#8E8E93;--mf-ter:#C7C7CC;--mf-sep:rgba(0,0,0,.08);--mf-input:rgba(0,0,0,.04);--mf-chip:rgba(0,0,0,.05);--mf-btn:#FFFFFF;`;
  (shadow.host as HTMLElement).style.cssText = `position:fixed;inset:auto;z-index:2147483600;${style}`;
}

function ensureUi(): ShadowRoot {
  if (shadow) return shadow;
  const host = document.createElement("div");
  host.id = HOST_ID;
  document.documentElement.appendChild(host);
  shadow = host.attachShadow({ mode: "closed" });
  const style = document.createElement("style");
  style.textContent = SHADOW_CSS;
  shadow.appendChild(style);
  applyThemeColors();
  window.matchMedia("(prefers-color-scheme: dark)").addEventListener("change", applyThemeColors);

  badgeBox = document.createElement("div");
  badgeBox.style.cssText = "position:fixed;display:flex;gap:6px;align-items:center;";
  badgeBox.style.display = "none";
  mainButton = document.createElement("button");
  mainButton.className = "mf-badge show";
  mainButton.title = "采集到墨坊";
  mainButton.innerHTML = ICON_COLLECT;
  mainButton.addEventListener("click", (event) => {
    event.stopPropagation();
    void quickCollect();
  });
  expandButton = document.createElement("button");
  expandButton.className = "mf-badge small show";
  expandButton.title = "采集选项";
  expandButton.innerHTML = ICON_EXPAND;
  expandButton.addEventListener("click", (event) => {
    event.stopPropagation();
    void togglePanel();
  });
  badgeBox.append(mainButton, expandButton);

  panel = document.createElement("div");
  panel.className = "mf-panel";
  toast = document.createElement("div");
  toast.className = "mf-toast";
  const dot = document.createElement("span");
  dot.className = "dot";
  toast.appendChild(dot);
  const toastText = document.createElement("span");
  toast.appendChild(toastText);

  shadow.append(badgeBox, panel, toast);
  return shadow;
}

// ── 定位与显隐 ─────────────────────────────────────────────────────────

function targetRect(): DOMRect | null {
  if (!currentTarget || !currentTarget.isConnected) return null;
  return currentTarget.getBoundingClientRect();
}

function positionBadge() {
  if (!badgeBox || !badgeVisible) return;
  const rect = targetRect();
  if (!rect || rect.width < 10 || rect.height < 10) {
    hideBadge();
    return;
  }
  const left = Math.min(window.innerWidth - 80, Math.max(4, rect.right - 70));
  const top = Math.min(window.innerHeight - 40, Math.max(4, rect.top + 8));
  badgeBox.style.left = `${Math.round(left)}px`;
  badgeBox.style.top = `${Math.round(top)}px`;
}

function showBadge(target: HTMLVideoElement | HTMLImageElement) {
  ensureUi();
  currentTarget = target;
  badgeVisible = true;
  if (hideTimer) {
    window.clearTimeout(hideTimer);
    hideTimer = null;
  }
  const isVideo = target instanceof HTMLVideoElement;
  expandButton!.style.display = isVideo ? "inline-flex" : "none";
  badgeBox!.style.display = "flex";
  mainButton!.classList.add("show");
  expandButton!.classList.add("show");
  positionBadge();
}

function hideBadge() {
  badgeVisible = false;
  currentTarget = null;
  if (badgeBox) badgeBox.style.display = "none";
  if (!panelOpen) closePanel();
}

function showToast(message: string, ok: boolean) {
  ensureUi();
  if (!toast) return;
  toast.className = `mf-toast ${ok ? "ok" : "err"}`;
  toast.style.display = "flex";
  (toast.lastElementChild as HTMLElement).textContent = message;
  window.setTimeout(() => {
    if (toast) toast.style.display = "none";
  }, 2600);
}

// ── 采集动作 ───────────────────────────────────────────────────────────

function mediaUrlOf(target: HTMLVideoElement | HTMLImageElement): string | null {
  const raw = target instanceof HTMLVideoElement
    ? target.currentSrc || target.src
    : target.currentSrc || target.src;
  if (!raw) return null;
  if (/^https?:/i.test(raw)) return raw;
  return null; // blob:/data: 由面板/后台候选兜底
}

function deriveFilename(target: HTMLVideoElement | HTMLImageElement): string {
  const hint =
    target.getAttribute("alt") ||
    target.getAttribute("aria-label") ||
    (target as HTMLVideoElement).getAttribute("title") ||
    "";
  const cleaned = hint.replace(/[\\/:*?"<>|\n\r]/g, " ").trim().slice(0, 60);
  if (cleaned && !cleaned.startsWith("blob:")) return cleaned;
  const fromTitle = document.title.replace(/[\\/:*?"<>|\n\r]/g, " ").trim().slice(0, 60);
  return fromTitle || "网页采集";
}

// 消息回执形状由调用点以泛型断言（后台按 type 分发，返回体彼此不同）。
async function sendMessage<T>(body: Record<string, unknown>): Promise<T> {
  return (await chrome.runtime.sendMessage(body)) as T;
}

async function quickCollect() {
  if (!currentTarget) return;
  await submitMedia(currentTarget);
}

/** 弹窗「采集本页」入口：优先刚悬停的目标（用户正看着的那张），否则取
 * 页内最大可见媒体。回传结果给弹窗展示。 */
function largestCollectable(): HTMLVideoElement | HTMLImageElement | null {
  let best: HTMLVideoElement | HTMLImageElement | null = null;
  let bestArea = 0;
  for (const element of document.querySelectorAll("video,img")) {
    if (!(element instanceof HTMLVideoElement) && !(element instanceof HTMLImageElement)) continue;
    if (!isCollectable(element)) continue;
    const rect = element.getBoundingClientRect();
    if (rect.width < 10 || rect.height < 10) continue;
    const style = getComputedStyle(element);
    if (style.visibility === "hidden" || style.display === "none") continue;
    const area = rect.width * rect.height;
    if (area > bestArea) {
      bestArea = area;
      best = element;
    }
  }
  return best;
}

// ── i18n（chrome.i18n 跟随浏览器语言；key 未命中时落中文兜底）─────────
const ZH_FALLBACK: Record<string, string> = {
  toastSubmitted: "已提交采集：",
  toastFail: "采集失败",
  toastNotRunning: "采集失败（墨坊未运行？）",
  toastNoAddress: "该元素没有可采集的地址",
  toastNoSniff: "未嗅探到可下载的视频地址",
  errNoMediaCollect: "本页没有可采集的图片或视频",
};
const t = (name: string, substitution?: string) => {
  const localized = chrome.i18n.getMessage(name, substitution ? [substitution] : undefined);
  if (localized) return localized;
  const base = ZH_FALLBACK[name];
  if (!base) return name;
  // 带占位的提交成功文案：模板形如「已提交采集：」。
  return substitution !== undefined ? `${base}${substitution}` : base;
};

chrome.runtime.onMessage.addListener((message: unknown, _sender, sendResponse) => {
  const type = (message as { type?: string } | null)?.type;
  // 弹窗「采集本页媒体」：优先刚悬停的目标（用户正看着的那张），否则
  // 取页内最大可见媒体。
  if (type === "collect-active") {
    void (async () => {
      const hovered = currentTarget && currentTarget.isConnected && isCollectable(currentTarget) ? currentTarget : null;
      const target = hovered ?? largestCollectable();
      if (!target) {
        sendResponse({ ok: false, error: t("errNoMediaCollect") });
        return;
      }
      sendResponse(await submitMedia(target));
    })();
    return true; // 异步 sendResponse
  }
  // 弹窗打开时的媒体计数（按钮可用态与计数 chip 的依据）。
  if (type === "count-media") {
    let count = 0;
    for (const element of document.querySelectorAll("video,img")) {
      if ((element instanceof HTMLVideoElement || element instanceof HTMLImageElement) && isCollectable(element)) count += 1;
    }
    sendResponse({ ok: true, images: 0, videos: count });
  }
  return false;
});

/** 解析目标地址并提交（徽章快速采集与弹窗「采集本页」共用）。 */
async function submitMedia(target: HTMLVideoElement | HTMLImageElement): Promise<{ ok: boolean; filename?: string; error?: string }> {
  let url = mediaUrlOf(target);
  const isVideo = target instanceof HTMLVideoElement;
  if (!url && isVideo && /^blob:/i.test(target.currentSrc || target.src || "")) {
    const result = await sendMessage<CandidatesResult>({ type: "candidates", payload: { pick: "video" } });
    url = result.best ?? null;
    if (!url) {
      showToast(t("toastNoSniff"), false);
      return { ok: false, error: "未嗅探到可下载的视频地址" };
    }
  }
  if (!url) {
    showToast(t("toastNoAddress"), false);
    return { ok: false, error: "该元素没有可采集的地址" };
  }
  const filename = deriveFilename(target);
  const result = await submit(url, filename, false, "");
  return { ...result, filename };
}

async function submit(url: string, filename: string, toClipboard: boolean, group: string): Promise<{ ok: boolean; error?: string }> {
  try {
    const result = await sendMessage<RuntimeSubmitResult>({
      type: "collect",
      payload: { url, referer: location.href, filename, toClipboard, group },
    });
    if (result.ok) {
      showToast(t("toastSubmitted", filename), true);
      closePanel();
      hideBadge();
      return { ok: true };
    }
    const error = result.error ?? t("toastFail");
    showToast(error, false);
    return { ok: false, error };
  } catch (error) {
    const message = error instanceof Error ? error.message : t("toastNotRunning");
    showToast(message, false);
    return { ok: false, error: message };
  }
}

// ── 面板 ───────────────────────────────────────────────────────────────

function flattenGroupOptions(nodes: GroupNode[], depth = 0, out: { path: string; label: string }[] = []) {
  for (const node of nodes) {
    out.push({ path: node.path, label: node.path === "" ? "未分组（库根）" : `${"　".repeat(depth)}${node.name}` });
    if (node.children?.length) flattenGroupOptions(node.children, depth + 1, out);
  }
  return out;
}

async function togglePanel() {
  if (panelOpen) {
    closePanel();
    return;
  }
  if (!currentTarget) return;
  ensureUi();
  panelOpen = true;
  const target = currentTarget;
  const isVideo = target instanceof HTMLVideoElement;
  const element = panel!;
  element.innerHTML = "";
  element.classList.add("open");

  const directUrl = mediaUrlOf(target);
  let candidates: SniffedCandidate[] = [];
  let bestUrl: string | null = directUrl;
  if (isVideo && (!directUrl || /^blob:/i.test(directUrl))) {
    const result = await sendMessage<CandidatesResult>({ type: "candidates", payload: { pick: "video" } });
    candidates = result.candidates ?? [];
    bestUrl = result.best ?? null;
  }

  const title = document.createElement("div");
  title.className = "mf-title";
  title.textContent = deriveFilename(target);
  element.appendChild(title);

  // 画质候选：多候选时给 chips（清单/不同体积直链）。
  let chosenUrl = bestUrl;
  const usable = candidates.filter((candidate) => {
    const kind = classifyMediaUrl(candidate.url);
    return kind === "manifest" || kind === "video" || kind === "audio";
  });
  if (usable.length > 1) {
    const row = document.createElement("div");
    row.className = "mf-row";
    row.innerHTML = `<span class="mf-label">画质候选</span>`;
    const chips = document.createElement("div");
    chips.className = "mf-chips";
    for (const candidate of usable.slice(0, 5)) {
      const chip = document.createElement("button");
      chip.className = "mf-chip";
      const kind = classifyMediaUrl(candidate.url);
      const size = candidate.size ? `${Math.round(candidate.size / 1024 / 1024)}MB` : "";
      chip.textContent = kind === "manifest" ? "流媒体" : size || "直链";
      chip.title = candidate.url;
      if (candidate.url === chosenUrl) chip.classList.add("on");
      chip.addEventListener("click", () => {
        chosenUrl = candidate.url;
        chips.querySelectorAll(".mf-chip").forEach((node) => node.classList.remove("on"));
        chip.classList.add("on");
      });
      chips.appendChild(chip);
    }
    element.append(row, chips);
  }

  const nameLabel = document.createElement("div");
  nameLabel.className = "mf-row";
  nameLabel.innerHTML = `<span class="mf-label">文件名</span>`;
  const nameInput = document.createElement("input");
  nameInput.className = "mf-input";
  nameInput.value = deriveFilename(target);
  element.append(nameLabel, nameInput);

  const groupLabel = document.createElement("div");
  groupLabel.className = "mf-row";
  groupLabel.innerHTML = `<span class="mf-label">保存到分组</span>`;
  const groupSelect = document.createElement("select");
  groupSelect.className = "mf-select";
  element.append(groupLabel, groupSelect);
  void (async () => {
    const result = await sendMessage<GroupsResult>({ type: "groups" });
    if (!result.ok || !result.groups) return;
    for (const option of flattenGroupOptions(result.groups)) {
      const item = document.createElement("option");
      item.value = option.path;
      item.textContent = option.label;
      groupSelect.appendChild(item);
    }
  })();

  const check = document.createElement("label");
  check.className = "mf-check";
  const checkBox = document.createElement("input");
  checkBox.type = "checkbox";
  const checkText = document.createElement("span");
  checkText.textContent = "采集后复制到剪贴板";
  check.append(checkBox, checkText);
  element.appendChild(check);

  const button = document.createElement("button");
  button.className = "mf-submit";
  button.innerHTML = `${ICON_COLLECT}<span>采集入库</span>`;
  button.addEventListener("click", () => {
    if (!chosenUrl) {
      showToast(t("toastNoSniff"), false);
      return;
    }
    button.disabled = true;
    void submit(chosenUrl, nameInput.value.trim() || deriveFilename(target), checkBox.checked, groupSelect.value);
  });
  element.appendChild(button);

  const foot = document.createElement("div");
  foot.className = "mf-foot";
  foot.textContent = "入库后自动缩略图 · 查重 · 图内文字检索";
  element.appendChild(foot);

  positionPanel();
}

function positionPanel() {
  if (!panel || !panelOpen) return;
  const rect = targetRect();
  const left = rect
    ? Math.min(window.innerWidth - 280, Math.max(6, rect.right - 280))
    : Math.max(6, window.innerWidth - 290);
  const top = rect
    ? Math.min(window.innerHeight - 340, Math.max(6, rect.bottom + 10))
    : 80;
  panel.style.left = `${Math.round(left)}px`;
  panel.style.top = `${Math.round(top)}px`;
}

function closePanel() {
  panelOpen = false;
  if (panel) {
    panel.classList.remove("open");
    panel.innerHTML = "";
  }
}

// ── 事件接线 ───────────────────────────────────────────────────────────

/** 站点给图片盖浮层/渐变/动作条后，mouseover 的 target 不是 <img> 本身
 * （closest 会扑空）。改用 elementsFromPoint 从命中点自顶向下找第一张
 * 合规的 img/video——覆盖层再厚也不影响（实站结构兼容）。 */
function collectableAt(clientX: number, clientY: number, fallbackTarget: EventTarget | null): HTMLVideoElement | HTMLImageElement | null {
  // 1) 自顶向下找命中点下的合规媒体（站点浮层/链接层盖住图片时也成立）。
  for (const element of document.elementsFromPoint(clientX, clientY)) {
    if (element instanceof HTMLVideoElement || element instanceof HTMLImageElement) {
      if (isCollectable(element)) return element;
    }
  }
  // 2) 兜底：部分站点给 <img> 设 pointer-events:none（点击交给外层卡片），
  //    命中测试拿不到它们。指针落在包裹容器上时 closest 只能向上找，还
  //    要在容器子孙里按命中点矩形匹配媒体。
  if (fallbackTarget instanceof Element) {
    const ancestor = fallbackTarget.closest("video,img");
    if ((ancestor instanceof HTMLVideoElement || ancestor instanceof HTMLImageElement) && isCollectable(ancestor)) {
      return ancestor;
    }
    let best: HTMLVideoElement | HTMLImageElement | null = null;
    let bestArea = 0;
    for (const element of fallbackTarget.querySelectorAll("video,img")) {
      if (!(element instanceof HTMLVideoElement || element instanceof HTMLImageElement)) continue;
      if (!isCollectable(element)) continue;
      const rect = element.getBoundingClientRect();
      if (clientX < rect.left || clientX >= rect.right || clientY < rect.top || clientY >= rect.bottom) continue;
      const area = rect.width * rect.height;
      if (area > bestArea) {
        bestArea = area;
        best = element;
      }
    }
    if (best) return best;
  }
  return null;
}

function isCollectable(element: HTMLVideoElement | HTMLImageElement): boolean {
  const rect = element.getBoundingClientRect();
  if (rect.width < 40 || rect.height < 40) return false;
  const source = element.currentSrc || element.src;
  if (!source) return false;
  if (/^blob:/i.test(source)) return element instanceof HTMLVideoElement;
  return /^https?:/i.test(source);
}

/** 指针坐标是否仍在目标矩形内（mouseout 会被「徽章弹在指针正下方」或站
 * 点浮层截断 hit-test 触发——坐标没出矩形就不是真的离开，不排隐藏）。
 * 曾缺这条：徽章闪两下自行消失（隐藏→重显循环）实机抓过。 */
function pointerStillInTarget(clientX: number, clientY: number): boolean {
  if (!currentTarget) return false;
  const rect = currentTarget.getBoundingClientRect();
  return clientX >= rect.left && clientX < rect.right && clientY >= rect.top && clientY < rect.bottom;
}

document.addEventListener(
  "mouseover",
  (event) => {
    const element = collectableAt(event.clientX, event.clientY, event.target);
    if (!element) return;
    if (element === currentTarget && badgeVisible) {
      // 同一目标的重复 mouseover 也要撤掉可能挂着的隐藏计时——鼠标在图
      // 片/徽章间往返时 mouseout 已排了 200ms 隐藏，不撤就是闪烁源头。
      if (hideTimer) {
        window.clearTimeout(hideTimer);
        hideTimer = null;
      }
      return;
    }
    showBadge(element);
  },
  { capture: true, passive: true },
);

document.addEventListener(
  "mouseout",
  (event) => {
    if (!currentTarget || !badgeVisible) return;
    const related = event.relatedTarget as Node | null;
    if (related && currentTarget.contains(related)) return;
    if (panelOpen) return; // 面板开着时保持
    // 坐标仍在图片矩形内 = 指针没离开（自家徽章/站点浮层截住了命中测
    // 试），不排隐藏——否则徽章会在指针悬停时自行消失。
    if (pointerStillInTarget(event.clientX, event.clientY)) return;
    hideTimer = window.setTimeout(() => {
      if (!panelOpen) hideBadge();
    }, 200);
  },
  { capture: true, passive: true },
);

document.addEventListener(
  "scroll",
  () => {
    if (panelOpen) positionPanel();
    if (!badgeVisible) return;
    if (currentTarget && currentTarget.isConnected) positionBadge();
    else hideBadge();
  },
  { capture: true, passive: true },
);

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && panelOpen) {
    event.stopPropagation();
    closePanel();
  }
}, { capture: true });
