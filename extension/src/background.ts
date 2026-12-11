//! 墨坊采集后台：右键菜单、媒体嗅探、与应用回环服务的通信枢纽。

import { bestCandidateFor, rankCandidates } from "./lib/sniff.ts";
import type { SniffedCandidate, SubmitPayload, NotePayload } from "./lib/types.ts";
import { CollectApiError, fetchGroups, fetchRecent, hello, ping, submitCollect, submitNote } from "./lib/api.ts";
import { loadSettings, saveSettings } from "./lib/settings.ts";
import type { CollectSettings } from "./lib/types.ts";

// ── 嗅探表：tabId → url → 候选 ────────────────────────────────────────

const CANDIDATE_CAP = 60;
const CANDIDATE_TTL_MS = 10 * 60 * 1000;

const tabCandidates = new Map<number, Map<string, SniffedCandidate>>();

function recordCandidate(tabId: number, url: string, mime?: string, size?: number) {
  if (!tabId || tabId < 0) return;
  let table = tabCandidates.get(tabId);
  if (!table) {
    table = new Map();
    tabCandidates.set(tabId, table);
  }
  table.set(url, { url, mime, size, at: Date.now() });
  if (table.size > CANDIDATE_CAP) {
    const oldest = [...table.values()].sort((a, b) => a.at - b.at)[0];
    if (oldest) table.delete(oldest.url);
  }
}

function candidatesFor(tabId: number): SniffedCandidate[] {
  const table = tabCandidates.get(tabId);
  if (!table) return [];
  const fresh = Date.now() - CANDIDATE_TTL_MS;
  return [...table.values()].filter((candidate) => candidate.at >= fresh);
}

chrome.webRequest.onResponseStarted.addListener(
  (details) => recordCandidate(details.tabId, details.url),
  { urls: ["http://*/*", "https://*/*"], types: ["media", "xmlhttprequest", "object", "other"] },
);
chrome.webRequest.onCompleted.addListener(
  (details) => {
    const length = details.responseHeaders?.find((header) => header.name.toLowerCase() === "content-length");
    const type = details.responseHeaders?.find((header) => header.name.toLowerCase() === "content-type");
    recordCandidate(
      details.tabId,
      details.url,
      type?.value?.split(";")[0],
      length?.value ? Number(length.value) : undefined,
    );
  },
  { urls: ["http://*/*", "https://*/*"], types: ["media", "xmlhttprequest", "object", "other"] },
  ["responseHeaders"],
);
chrome.tabs.onRemoved.addListener((tabId) => tabCandidates.delete(tabId));

// ── 右键菜单 ──────────────────────────────────────────────────────────

// SW 每次启动都重建（top-level）：曾放在 onInstalled 里——开发者「重新
// 加载」扩展不触发 onInstalled，刷新后右键菜单全部消失（实测抓过）。
// removeAll 先行，SW 唤醒重建时不会 duplicate id 报错。
chrome.contextMenus.removeAll(() => {
  chrome.contextMenus.create({ id: "mofang-selection", title: "存入墨坊：选中文字", contexts: ["selection"] });
  chrome.contextMenus.create({ id: "mofang-link", title: "存入墨坊：链接收藏", contexts: ["link"] });
  chrome.contextMenus.create({ id: "mofang-image", title: "存入墨坊：图片", contexts: ["image"] });
  chrome.contextMenus.create({ id: "mofang-video", title: "存入墨坊：视频", contexts: ["video"] });
});

function deriveFilename(prefix: string, extension: string): string {
  const cleaned = prefix.replace(/[\\/:*?"<>|\n\r\t]/g, " ").trim().slice(0, 80);
  return `${cleaned || "网页采集"}${extension}`;
}

chrome.contextMenus.onClicked.addListener((info, tab) => {
  void (async () => {
    let settings = await loadSettings();
    if (!settings.token) {
      // 右键直达（弹窗从未打开过）也要自动配对。
      const paired = await autoPair(settings.port);
      if (paired) {
        settings = { ...paired, defaultGroup: settings.defaultGroup };
        await saveSettings({ port: settings.port, token: settings.token });
      }
    }
    const group = settings.defaultGroup;
    const referer = tab?.url;
    try {
      if (info.menuItemId === "mofang-selection" && info.selectionText) {
        const payload: NotePayload = {
          content: info.selectionText,
          filename: deriveFilename((tab?.title ?? "网页摘录").slice(0, 40), ".txt"),
          group,
        };
        await withAutoPair(settings, (s) => submitNote(s.port, s.token, payload));
      } else if (info.menuItemId === "mofang-link" && info.linkUrl) {
        const payload: NotePayload = {
          content: `[InternetShortcut]\r\nURL=${info.linkUrl}\r\n`,
          filename: deriveFilename(info.linkUrl.replace(/^https?:\/\//, "").slice(0, 40), ".url"),
          group,
        };
        await withAutoPair(settings, (s) => submitNote(s.port, s.token, payload));
      } else if (info.menuItemId === "mofang-image" && info.srcUrl) {
        const payload: SubmitPayload = {
          url: info.srcUrl,
          referer,
          filename: deriveFilename(info.srcUrl.split("/").pop()?.split("?")[0] ?? "图片", ""),
          group,
        };
        await withAutoPair(settings, (s) => submitCollect(s.port, s.token, payload));
      } else if (info.menuItemId === "mofang-video") {
        const candidates = tab?.id != null ? candidatesFor(tab.id) : [];
        const best = bestCandidateFor(candidates);
        const url = best?.url ?? info.srcUrl;
        if (!url) return;
        const payload: SubmitPayload = {
          url,
          referer,
          filename: deriveFilename((tab?.title ?? "视频").slice(0, 40), ".mp4"),
          group,
        };
        await withAutoPair(settings, (s) => submitCollect(s.port, s.token, payload));
      }
    } catch {
      // 右键入口没有页面内回执，失败留给采集记录（弹窗）与日志；避免未
      // 处理拒绝。
    }
  })();
});

// ── 消息路由 ──────────────────────────────────────────────────────────

interface EnvelopePayload extends Partial<SubmitPayload>, Partial<NotePayload> {
  pick?: "video";
}

interface MessageEnvelope {
  type: "collect" | "note" | "candidates" | "groups" | "ping" | "recent";
  payload?: EnvelopePayload;
}

/** 自动配对握手：应用侧 /collect/hello 免口令但带来源门禁（只服务扩展
 * 上下文），返回 {port, token}。拿不到（应用未运行）返回 null。 */
async function autoPair(port: number): Promise<CollectSettings | null> {
  const found = await hello(port).catch(() => null);
  if (!found?.token) return null;
  return { port: found.port, token: found.token, defaultGroup: "" };
}

/** 请求失败（连不上=0 / 口令失效=403）时自动重握手并重试一次——端口
 * 更换、口令轮换都能自愈，用户永远不需要手动粘贴配对码。 */
async function withAutoPair<T>(settings: CollectSettings, run: (s: CollectSettings) => Promise<T>): Promise<T> {
  try {
    return await run(settings);
  } catch (error) {
    if (!(error instanceof CollectApiError) || (error.status !== 0 && error.status !== 403)) throw error;
    const next = await autoPair(settings.port);
    if (!next) throw error;
    await saveSettings({ port: next.port, token: next.token });
    return run({ ...next, defaultGroup: settings.defaultGroup });
  }
}

chrome.runtime.onMessage.addListener((rawMessage: unknown, sender, sendResponse) => {
  const message = rawMessage as MessageEnvelope;
  void (async () => {
    // 整个处理体（含 loadSettings）都在 try 内：冷启动时 storage 偶发
    // 拒绝会让 Promise 无声挂掉，sendResponse 永不回——弹窗就永远停在
    // 「连接中」（实测抓过）。任何异常都回错误包。
    try {
      let settings = await loadSettings();
      if (!settings.token) {
        // 无口令先握手（首次安装零手动步骤）；失败不影响后续错误展示。
        const paired = await autoPair(settings.port);
        if (paired) {
          settings = { ...paired, defaultGroup: settings.defaultGroup };
          await saveSettings({ port: settings.port, token: settings.token });
        }
      }
      switch (message.type) {
        case "collect": {
          const url = message.payload?.url ?? "";
          if (!url) {
            sendResponse({ ok: false, error: "缺少采集地址" });
            break;
          }
          const result = await withAutoPair(settings, (s) =>
            submitCollect(s.port, s.token, {
              url,
              referer: message.payload?.referer,
              filename: message.payload?.filename,
              toClipboard: message.payload?.toClipboard,
              group: message.payload?.group ?? s.defaultGroup,
            }),
          );
          sendResponse({ ok: true, taskId: result.taskId });
          break;
        }
        case "note": {
          const result = await withAutoPair(settings, (s) =>
            submitNote(s.port, s.token, {
              content: message.payload?.content ?? "",
              filename: message.payload?.filename,
              group: message.payload?.group ?? s.defaultGroup,
            }),
          );
          sendResponse({ ok: true, path: result.path });
          break;
        }
        case "candidates": {
          const tabId = sender.tab?.id;
          const list = tabId != null ? candidatesFor(tabId) : [];
          const picked = message.payload?.pick === "video" ? bestCandidateFor(list) : null;
          sendResponse({ ok: true, candidates: rankCandidates(list), best: picked?.url ?? null });
          break;
        }
        case "groups":
          sendResponse({ ok: true, groups: (await withAutoPair(settings, (s) => fetchGroups(s.port, s.token))).groups });
          break;
        case "ping": {
          const probe = await withAutoPair(settings, (s) => ping(s.port, s.token));
          sendResponse({ ok: true, version: probe.version });
          break;
        }
        case "recent":
          sendResponse({ ok: true, tasks: (await withAutoPair(settings, (s) => fetchRecent(s.port, s.token))).tasks });
          break;
        default:
          sendResponse({ ok: false, error: "未知消息类型" });
      }
    } catch (error) {
      sendResponse({ ok: false, error: error instanceof Error ? error.message : String(error) });
    }
  })();
  return true; // 异步 sendResponse
});
