import { describe, expect, it } from "vitest";

import { bestCandidateFor, classifyMediaUrl, rankCandidates } from "./sniff.ts";

describe("媒体地址分类", () => {
  it("识别清单/视频/音频/图片", () => {
    expect(classifyMediaUrl("https://cdn.example.com/live/index.m3u8?sign=1")).toBe("manifest");
    expect(classifyMediaUrl("https://cdn.example.com/dash/manifest.mpd")).toBe("manifest");
    expect(classifyMediaUrl("https://cdn.example.com/v/clip.MP4?t=1")).toBe("video");
    expect(classifyMediaUrl("https://cdn.example.com/v/clip.webm")).toBe("video");
    expect(classifyMediaUrl("https://cdn.example.com/a/song.flac")).toBe("audio");
    expect(classifyMediaUrl("https://cdn.example.com/a/图.png")).toBe("image");
    expect(classifyMediaUrl("https://example.com/page.html")).toBe("other");
    expect(classifyMediaUrl("blob:https://example.com/uuid")).toBe("other");
    expect(classifyMediaUrl("data:image/png;base64,xx")).toBe("other");
  });
});

describe("候选排序", () => {
  const at = 1000;

  it("去重（同 URL 留最新）、丢小杂音、清单优先、体积降序", () => {
    const ranked = rankCandidates([
      { url: "https://a.com/font.woff2", at },
      { url: "https://a.com/track?id=1", at },
      { url: "https://a.com/index.m3u8?sign=2", size: 1000, at },
      { url: "https://a.com/index.m3u8?sign=2", size: 1000, at: at + 1 },
      { url: "https://a.com/720.mp4", size: 500 * 1024 * 1024, at },
      { url: "https://a.com/1080.mp4", size: 1500 * 1024 * 1024, at },
    ]);
    expect(ranked.map((candidate) => candidate.url)).toEqual([
      "https://a.com/index.m3u8?sign=2",
      "https://a.com/1080.mp4",
      "https://a.com/720.mp4",
    ]);
  });

  it("首选地址取清单或最大视频", () => {
    expect(
      bestCandidateFor([
        { url: "https://a.com/360.mp4", size: 100, at },
        { url: "https://a.com/index.m3u8", size: 10, at },
      ])?.url,
    ).toBe("https://a.com/index.m3u8");
    expect(bestCandidateFor([{ url: "https://a.com/x.mp4", size: 9, at }])?.url).toBe(
      "https://a.com/x.mp4",
    );
    expect(bestCandidateFor([{ url: "https://a.com/page.html", at }])).toBeNull();
  });
});
