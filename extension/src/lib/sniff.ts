/** 媒体地址分类与候选排序（纯函数）：内容脚本点视频时从嗅探表里挑真实
 * 可下载地址（blob:/MSE 场景的兜底），后台收 webRequest 事件时入库判型。
 */

import type { SniffedCandidate } from "./types.ts";

export type MediaKind = "manifest" | "video" | "audio" | "image" | "other";

const MANIFEST_EXTENSIONS = [".m3u8", ".m3u", ".mpd"];
const VIDEO_EXTENSIONS = [".mp4", ".webm", ".mkv", ".mov", ".m4v", ".flv", ".ts"];
const AUDIO_EXTENSIONS = [".mp3", ".m4a", ".aac", ".flac", ".ogg", ".opus", ".wav"];
const IMAGE_EXTENSIONS = [".jpg", ".jpeg", ".png", ".webp", ".gif", ".avif", ".bmp"];

function urlBarePath(url: string): string {
  return url.split(/[?#]/)[0] ?? url;
}

function hasExtension(url: string, extensions: string[]): boolean {
  const lower = urlBarePath(url).toLowerCase();
  return extensions.some((extension) => lower.endsWith(extension));
}

export function classifyMediaUrl(url: string): MediaKind {
  if (/^data:/i.test(url) || /^blob:/i.test(url)) return "other";
  if (hasExtension(url, MANIFEST_EXTENSIONS)) return "manifest";
  if (hasExtension(url, VIDEO_EXTENSIONS)) return "video";
  if (hasExtension(url, AUDIO_EXTENSIONS)) return "audio";
  if (hasExtension(url, IMAGE_EXTENSIONS)) return "image";
  if (/video\//i.test(url)) return "video";
  return "other";
}

const KIND_WEIGHT: Record<MediaKind, number> = {
  manifest: 4,
  video: 3,
  audio: 2,
  image: 1,
  other: 0,
};

/** 候选排序：去重（同 URL 留最新）、丢弃明显非媒体，清单优先、其余按
 * 体积降序、新者优先。limit 兜底防一次吐几十条。 */
export function rankCandidates(
  candidates: SniffedCandidate[],
  limit = 12,
): SniffedCandidate[] {
  const byUrl = new Map<string, SniffedCandidate>();
  for (const candidate of candidates) {
    if (!/^https?:/i.test(candidate.url)) continue;
    if (classifyMediaUrl(candidate.url) === "other" && (candidate.size ?? 0) < 512 * 1024) {
      continue;
    }
    const existing = byUrl.get(candidate.url);
    if (!existing || candidate.at > existing.at) {
      byUrl.set(candidate.url, candidate);
    }
  }
  return [...byUrl.values()]
    .sort((a, b) => {
      const kindDelta = KIND_WEIGHT[classifyMediaUrl(b.url)] - KIND_WEIGHT[classifyMediaUrl(a.url)];
      if (kindDelta !== 0) return kindDelta;
      const sizeDelta = (b.size ?? 0) - (a.size ?? 0);
      if (sizeDelta !== 0) return sizeDelta;
      return b.at - a.at;
    })
    .slice(0, limit);
}

/** 为「点了某个视频元素」挑首选地址：清单或视频里最大的那个。 */
export function bestCandidateFor(candidates: SniffedCandidate[]): SniffedCandidate | null {
  const ranked = rankCandidates(candidates).filter((candidate) => {
    const kind = classifyMediaUrl(candidate.url);
    return kind === "manifest" || kind === "video" || kind === "audio";
  });
  return ranked[0] ?? null;
}
