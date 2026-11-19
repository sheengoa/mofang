import { describe, expect, it } from "vitest";
import {
  buildRadialPreviewSegments,
  isContentPreviewAvailable,
  splitStashAttachments,
  splitTextChunks,
  STASH_IMAGE_PLACEHOLDER,
  TEXT_DETAIL_CHUNK_CHARS,
} from "./preview";

describe("isContentPreviewAvailable", () => {
  it("makes every supported content type expandable", () => {
    expect(isContentPreviewAvailable({ type: "text" }, false)).toBe(true);
    expect(isContentPreviewAvailable({ type: "image" }, false)).toBe(true);
    expect(isContentPreviewAvailable({ type: "link" }, false)).toBe(true);
    expect(isContentPreviewAvailable({ type: "file" }, false)).toBe(true);
    expect(isContentPreviewAvailable({ type: "phrase" }, false)).toBe(true);
  });

  it("keeps image attachments and clipped content expandable", () => {
    expect(isContentPreviewAvailable({ type: "unknown", hasImages: true }, false)).toBe(true);
    expect(isContentPreviewAvailable({ type: "unknown" }, true)).toBe(true);
    expect(isContentPreviewAvailable({ type: "unknown" }, false)).toBe(false);
  });
});

describe("buildRadialPreviewSegments", () => {
  it("keeps text and object-placeholder images in document order", () => {
    expect(buildRadialPreviewSegments(
      `开头${STASH_IMAGE_PLACEHOLDER}中间${STASH_IMAGE_PLACEHOLDER}结尾`,
      ["first.png", "second.png"],
    )).toEqual([
      { type: "text", content: "开头" },
      { type: "image", path: "first.png" },
      { type: "text", content: "中间" },
      { type: "image", path: "second.png" },
      { type: "text", content: "结尾" },
    ]);
  });

  it("supports legacy numbered image markers", () => {
    expect(buildRadialPreviewSegments(
      "开头[Image #1]结尾",
      ["first.png"],
    )).toEqual([
      { type: "text", content: "开头" },
      { type: "image", path: "first.png" },
      { type: "text", content: "结尾" },
    ]);
  });

  it("returns one text segment for ordinary content", () => {
    expect(buildRadialPreviewSegments("普通文本", [])).toEqual([
      { type: "text", content: "普通文本" },
    ]);
  });
});

describe("splitTextChunks", () => {
  it("returns a single chunk for short content", () => {
    expect(splitTextChunks("普通文本")).toEqual(["普通文本"]);
    expect(splitTextChunks("a".repeat(TEXT_DETAIL_CHUNK_CHARS))).toEqual([
      "a".repeat(TEXT_DETAIL_CHUNK_CHARS),
    ]);
  });

  it("splits long content into ordered chunks that reassemble losslessly", () => {
    const content = `${"汉".repeat(180_000)}tail`;
    const chunks = splitTextChunks(content);
    expect(chunks.length).toBeGreaterThan(1);
    expect(chunks.join("")).toBe(content);
    for (const chunk of chunks) {
      expect(chunk.length).toBeGreaterThan(0);
      expect(chunk.length).toBeLessThanOrEqual(TEXT_DETAIL_CHUNK_CHARS);
    }
  });

  it("never splits a surrogate pair across chunk boundaries", () => {
    // 代理对恰好骑在切分边界上：块尾不得以高代理结尾，块首不得以低代理开头。
    const content = `a`.repeat(TEXT_DETAIL_CHUNK_CHARS - 1) + "😀" + "b".repeat(50);
    const chunks = splitTextChunks(content);
    expect(chunks.length).toBe(2);
    expect(chunks.join("")).toBe(content);
    for (const chunk of chunks) {
      expect(/[\uD800-\uDBFF]$/.test(chunk)).toBe(false);
      expect(/^[\uDC00-\uDFFF]/.test(chunk)).toBe(false);
    }
  });
});

describe("splitStashAttachments", () => {
  it("splits attachments images before files by placeholder count", () => {
    // 字面计数按序消费：正文里手打的更高编号字面量不计入分界。
    expect(splitStashAttachments(
      "正文[Image #1]提到[Image #5]字样",
      ["a.png", "b.png", "c.pdf"],
    )).toEqual({ imagePaths: ["a.png"], filePaths: ["b.png", "c.pdf"] });

    expect(splitStashAttachments(
      `图${STASH_IMAGE_PLACEHOLDER}附件[File #1]`,
      ["a.png", "c.pdf"],
    )).toEqual({ imagePaths: ["a.png"], filePaths: ["c.pdf"] });

    // 旧记录全图片：拆分恒为全部图片、无文件。
    expect(splitStashAttachments("图[Image #1]", ["a.png"]))
      .toEqual({ imagePaths: ["a.png"], filePaths: [] });
  });
});

describe("buildRadialPreviewSegments with file attachments", () => {
  it("renders interleaved image and file segments in position order", () => {
    expect(buildRadialPreviewSegments(
      `前[File #1]中${STASH_IMAGE_PLACEHOLDER}又[File #2]后`,
      ["first.png"],
      ["a.pdf", "b.zip"],
    )).toEqual([
      { type: "text", content: "前" },
      { type: "file", name: "a.pdf", path: "a.pdf" },
      { type: "text", content: "中" },
      { type: "image", path: "first.png" },
      { type: "text", content: "又" },
      { type: "file", name: "b.zip", path: "b.zip" },
      { type: "text", content: "后" },
    ]);
  });

  it("appends attachments without markers at the tail instead of dropping them", () => {
    expect(buildRadialPreviewSegments(
      "纯文字",
      ["a.png"],
      ["b.pdf"],
    )).toEqual([
      { type: "text", content: "纯文字" },
      { type: "image", path: "a.png" },
      { type: "file", name: "b.pdf", path: "b.pdf" },
    ]);
  });
});
