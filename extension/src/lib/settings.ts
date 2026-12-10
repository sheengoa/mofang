/** 配对与偏好的本地存储（chrome.storage.local）。 */

import type { CollectSettings } from "./types.ts";

const KEYS = "mofang.settings";

export const DEFAULT_SETTINGS: CollectSettings = {
  port: 52780,
  token: "",
  defaultGroup: "",
};

export async function loadSettings(): Promise<CollectSettings> {
  const stored = await chrome.storage.local.get(KEYS);
  return { ...DEFAULT_SETTINGS, ...(stored[KEYS] ?? {}) };
}

export async function saveSettings(patch: Partial<CollectSettings>): Promise<CollectSettings> {
  const merged = { ...(await loadSettings()), ...patch };
  await chrome.storage.local.set({ [KEYS]: merged });
  return merged;
}
