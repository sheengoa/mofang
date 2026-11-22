import { describe, expect, it } from "vitest";
import {
  buildRadialPreviewSegments,
  isContentPreviewAvailable,
  singleMediaSegment,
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
    )).toEqual({ imagePaths: ["a.png"], videoPaths: [], filePaths: ["b.png", "c.pdf"] });

    expect(splitStashAttachments(
      `图${STASH_IMAGE_PLACEHOLDER}附件[File #1]`,
      ["a.png", "c.pdf"],
    )).toEqual({ imagePaths: ["a.png"], videoPaths: [], filePaths: ["c.pdf"] });

    // 旧记录全图片：拆分恒为全部图片、无文件。
    expect(splitStashAttachments("图[Image #1]", ["a.png"]))
      .toEqual({ imagePaths: ["a.png"], videoPaths: [], filePaths: [] });

    // 视频边界 = 图片占位数 + [Video #N] 按序计数：图片 → 视频 → 文件。
    expect(splitStashAttachments(
      "文[Image #1]案[Video #1]尾[File #1]",
      ["a.png", "clip.mp4", "材料.zip"],
    )).toEqual({ imagePaths: ["a.png"], videoPaths: ["clip.mp4"], filePaths: ["材料.zip"] });
  });
});

describe("buildRadialPreviewSegments with file attachments", () => {
  it("renders interleaved image and file segments in position order", () => {
    expect(buildRadialPreviewSegments(
      `前[File #1]中${STASH_IMAGE_PLACEHOLDER}又[File #2]后`,
      ["first.png"],
      [],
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
      [],
      ["b.pdf"],
    )).toEqual([
      { type: "text", content: "纯文字" },
      { type: "image", path: "a.png" },
      { type: "file", name: "b.pdf", path: "b.pdf" },
    ]);

    // 视频段：独立 video 变体（详情页/径向面板渲染为播放器）。
    expect(buildRadialPreviewSegments(
      "片头[Video #1]片尾",
      [],
      ["clip.mp4"],
      [],
    )).toEqual([
      { type: "text", content: "片头" },
      { type: "video", path: "clip.mp4" },
      { type: "text", content: "片尾" },
    ]);

    // 缺 Video token 的视频附件容错尾追（预览不丢信息）。
    expect(buildRadialPreviewSegments(
      "无标记",
      [],
      ["clip.mp4"],
      [],
    )).toEqual([
      { type: "text", content: "无标记" },
      { type: "video", path: "clip.mp4" },
    ]);
  });
});

// parseResourceMarkdownSegments：文件承载 .md 的图片/附件引用反解析。
// 回归锚点：详情页曾把 markdown 图片引用当纯文本渲染，图片全部不可见。
import { parseResourceMarkdownSegments, resolveRelativeResourceRef, resolveStashEditSource } from "./preview";
import { groupResourceMarkdownFlow, resourceTextToRadialSegments } from "./preview";

describe("resolveRelativeResourceRef", () => {
  it("resolves ./ and ../ segments against the markdown directory", () => {
    expect(resolveRelativeResourceRef("C:/库", ".copy-creator/attachments/tx/image-1.png")).toBe(
      "C:/库/.copy-creator/attachments/tx/image-1.png",
    );
    expect(resolveRelativeResourceRef("C:/库/分镜提示词", "../.copy-creator/attachments/tx/a.png")).toBe(
      "C:/库/.copy-creator/attachments/tx/a.png",
    );
    expect(resolveRelativeResourceRef("C:/库/分镜提示词", "./notes/a.png")).toBe(
      "C:/库/分镜提示词/notes/a.png",
    );
  });

  it("normalizes backslashes and keeps absolute refs untouched", () => {
    expect(resolveRelativeResourceRef("C:/库", ".copy-creator\\attachments\\a.png")).toBe(
      "C:/库/.copy-creator/attachments/a.png",
    );
    expect(resolveRelativeResourceRef("C:/库", "C:/其他目录/a.png")).toBe("C:/其他目录/a.png");
    expect(resolveRelativeResourceRef(undefined, ".copy-creator/a.png")).toBe(".copy-creator/a.png");
  });

  it("keeps leading slash for absolute base directories", () => {
    expect(resolveRelativeResourceRef("/lib/分组", "../.copy-creator/a.png")).toBe(
      "/lib/.copy-creator/a.png",
    );
  });
});

describe("parseResourceMarkdownSegments", () => {
  it("splits interleaved image, file and text segments with original offsets", () => {
    const content = "开场![截图 1](.copy-creator/attachments/tx/image-1.png)中段[附件 1](.copy-creator/attachments/tx/材料.zip)结尾";
    const imageStart = content.indexOf("![截图 1]");
    const fileStart = content.indexOf("[附件 1]");
    expect(parseResourceMarkdownSegments(content, "C:/库/两条.md")).toEqual([
      { kind: "text", text: "开场", start: 0 },
      {
        kind: "image",
        path: "C:/库/.copy-creator/attachments/tx/image-1.png",
        alt: "截图 1",
        start: imageStart,
        end: imageStart + "![截图 1](.copy-creator/attachments/tx/image-1.png)".length,
      },
      { kind: "text", text: "中段", start: content.indexOf("中段") },
      {
        kind: "file",
        path: "C:/库/.copy-creator/attachments/tx/材料.zip",
        name: "材料.zip",
        index: 1,
        start: fileStart,
        end: fileStart + "[附件 1](.copy-creator/attachments/tx/材料.zip)".length,
      },
      { kind: "text", text: "结尾", start: content.indexOf("结尾") },
    ]);
  });

  it("matches the writer format with group-depth relative prefixes", () => {
    const content = "![截图 2](../.copy-creator/attachments/item/image-2.png)";
    expect(parseResourceMarkdownSegments(content, "C:/库/分镜提示词/两条.md")).toEqual([
      {
        kind: "image",
        path: "C:/库/.copy-creator/attachments/item/image-2.png",
        alt: "截图 2",
        start: 0,
        end: content.length,
      },
    ]);
  });

  it("returns empty for content without references (legacy passthrough)", () => {
    expect(parseResourceMarkdownSegments("纯文本正文", "C:/库/a.md")).toEqual([]);
    expect(parseResourceMarkdownSegments("正文 ![不是引用](  \n", "C:/库/a.md")).toEqual([]);
  });

  it("keeps text offsets stable across multiple references", () => {
    const content = "A![截图 1](.a.png)B![截图 2](.b.png)C";
    const segments = parseResourceMarkdownSegments(content, "C:/库/a.md");
    expect(segments.map((segment) => segment.kind)).toEqual([
      "text", "image", "text", "image", "text",
    ]);
    const texts = segments.filter((segment) => segment.kind === "text");
    expect(texts.map((segment) => (segment.kind === "text" ? segment.start : -1))).toEqual([
      0, content.indexOf("B"), content.indexOf("C"),
    ]);
  });
});

// resolveStashEditSource：编辑回填唯一入口。回归锚点：文件承载 .md 的
// 正文是引用格式（无 token），直接按 token 拆会把图片/视频附件全部误归
// 文件类，保存时重复编码成 [附件 N]。
describe("resolveStashEditSource", () => {
  it("token 路径：数据库记录按 attachments 顺序约定拆分，正文原样", () => {
    expect(resolveStashEditSource(
      "文[Image #1]案[Video #1]尾[File #1]",
      ["a.png", "clip.mp4", "材料.zip"],
    )).toEqual({
      content: "文[Image #1]案[Video #1]尾[File #1]",
      imagePaths: ["a.png"],
      videoPaths: ["clip.mp4"],
      filePaths: ["材料.zip"],
    });
  });

  it("引用路径：.md 引用反解回 token，附件按引用族拆分", () => {
    const content = "开场![截图 1](.copy-creator/attachments/tx/image-1.png)中段[视频 1](.copy-creator/attachments/tx/成片.mp4)后段[附件 1](.copy-creator/attachments/tx/材料.zip)结尾";
    const attachments = [
      "C:/库/.copy-creator/attachments/tx/image-1.png",
      "C:/库/.copy-creator/attachments/tx/成片.mp4",
      "C:/库/.copy-creator/attachments/tx/材料.zip",
    ];
    expect(resolveStashEditSource(content, attachments, "C:/库/两条.md")).toEqual({
      content: "开场[Image #1]中段[Video #1]后段[File #1]结尾",
      imagePaths: [attachments[0]],
      videoPaths: [attachments[1]],
      filePaths: [attachments[2]],
    });
  });

  it("无附件：正文零改动（手打引用的纯文本记录不被误转）", () => {
    const handTyped = "教程正文 ![截图 1](x.png) 保持原样";
    expect(resolveStashEditSource(handTyped, [])).toEqual({
      content: handTyped,
      imagePaths: [],
      videoPaths: [],
      filePaths: [],
    });
  });

  it("图片族 = 附件余量：引用被手删时仍与附件序对齐（缺 token 尾追容错）", () => {
    // 视频引用序号到 2 → 视频族 2 个；图片引用全部缺失 → 图片族吃余量，
    // 编辑器端按「缺 token 尾追」重建标记。
    const content = "[视频 1](.a/clip-1.mp4)中间[视频 2](.a/clip-2.mp4)尾[附件 1](.a/材料.zip)";
    const attachments = ["i1.png", "i2.png", "i3.png", "c1.mp4", "c2.mp4", "z.zip"];
    expect(resolveStashEditSource(content, attachments, "C:/库/两条.md")).toEqual({
      content: "[Video #1]中间[Video #2]尾[File #1]",
      imagePaths: ["i1.png", "i2.png", "i3.png"],
      videoPaths: ["c1.mp4", "c2.mp4"],
      filePaths: ["z.zip"],
    });
  });
});

describe("resourceTextToRadialSegments", () => {
  it("无引用回退整段文本（零行为变化）", () => {
    expect(resourceTextToRadialSegments("第一行\n第二行", "C:/库/两条.md")).toEqual([
      { type: "text", content: "第一行\n第二行" },
    ]);
  });

  it("引用切段映射为交错段：文本原文、相对引用解析为绝对路径、文件带原名", () => {
    const content = "开场![截图 1](.copy-creator/attachments/tx/i.png)中间[视频 1](.copy-creator/attachments/tx/v.mp4)尾[附件 1](.copy-creator/attachments/tx/材料.zip)";
    expect(resourceTextToRadialSegments(content, "C:/库/两条.md")).toEqual([
      { type: "text", content: "开场" },
      { type: "image", path: "C:/库/.copy-creator/attachments/tx/i.png" },
      { type: "text", content: "中间" },
      { type: "video", path: "C:/库/.copy-creator/attachments/tx/v.mp4" },
      { type: "text", content: "尾" },
      { type: "file", name: "材料.zip", path: "C:/库/.copy-creator/attachments/tx/材料.zip" },
    ]);
  });
});

describe("groupResourceMarkdownFlow", () => {
  it("无换行的连续引用与文本同行内联（粘贴时 token 不换行）", () => {
    const segments = parseResourceMarkdownSegments(
      "开头![截图 1](.a.png)![截图 2](.b.png)中间[视频 1](.c.mp4)结尾",
      "C:/库/两条.md",
    );
    expect(groupResourceMarkdownFlow(segments)).toEqual([
      [
        { kind: "text", text: "开头", start: 0 },
        { kind: "image", path: "C:/库/.a.png", alt: "截图 1" },
        { kind: "image", path: "C:/库/.b.png", alt: "截图 2" },
        { kind: "text", text: "中间", start: 32 },
        { kind: "video", path: "C:/库/.c.mp4" },
        { kind: "text", text: "结尾", start: 48 },
      ],
    ]);
  });

  it("换行拆行、空行产出空数组行、偏移按原文累计", () => {
    const content = "第一行\n\n![截图 1](.a.png)\n尾行";
    const segments = parseResourceMarkdownSegments(content, "C:/库/两条.md");
    expect(groupResourceMarkdownFlow(segments)).toEqual([
      [{ kind: "text", text: "第一行", start: 0 }],
      [],
      [{ kind: "image", path: "C:/库/.a.png", alt: "截图 1" }],
      [{ kind: "text", text: "尾行", start: 21 }],
    ]);
  });
});

describe("singleMediaSegment", () => {
  const kindOf = (segment: { type: string }) => segment.type;
  const textOf = (segment: { type: string; content?: string }) =>
    segment.type === "text" ? (segment.content ?? null) : null;

  it("单媒体文档（空白文本 + 一个媒体段）返回该媒体段", () => {
    const segments = [
      { type: "text", content: "  \n" },
      { type: "image", path: "a.png" },
    ];
    expect(singleMediaSegment(segments, kindOf, textOf)).toEqual(segments[1]);
  });

  it("含实质文本或多段媒体返回 null（走段落流胶囊）", () => {
    expect(singleMediaSegment(
      [{ type: "text", content: "有正文" }, { type: "image", path: "a.png" }],
      kindOf,
      textOf,
    )).toBeNull();
    expect(singleMediaSegment(
      [{ type: "image", path: "a.png" }, { type: "image", path: "b.png" }],
      kindOf,
      textOf,
    )).toBeNull();
    expect(singleMediaSegment([], kindOf, textOf)).toBeNull();
  });

  it("audio 也按媒体计（单音频文档返回该段，渲染方自行内联）", () => {
    const segments = [{ type: "audio", path: "a.mp3" }];
    expect(singleMediaSegment(segments, kindOf, textOf)).toEqual(segments[0]);
  });
});
