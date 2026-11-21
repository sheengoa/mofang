import { describe, expect, it } from "vitest";
import {
  getResourcePath,
  getResourceSummary,
  isResourceRecord,
  recordDisplayName,
  recordTextEditable,
  replaceStashAttachmentTokens,
  resourceTextPreviewPath,
} from "./records";

describe("getResourcePath", () => {
  it("prefers the current path for file and image records while retaining content fallback", () => {
    expect(getResourcePath({
      type: "file",
      content: "C:/old/audio.mp3",
      resource_path: "C:/new/audio.mp3",
    })).toBe("C:/new/audio.mp3");
    expect(getResourcePath({
      type: "image",
      content: "C:/old/cover.png",
      resource_path: "C:/new/cover.png",
    })).toBe("C:/new/cover.png");
    expect(getResourcePath({ type: "image", content: "C:/stash/image.png" })).toBe(
      "C:/stash/image.png",
    );
  });
});

describe("isResourceRecord", () => {
  it("recognizes records stored in the resource library", () => {
    expect(isResourceRecord({ group_name: "项目资料", storage_mode: "resource" })).toBe(true);
    expect(isResourceRecord({ group_name: "", storage_mode: "resource" })).toBe(true);
  });

  it("never treats database records as resources, even with a group name", () => {
    expect(isResourceRecord({ group_name: "旧资源", storage_mode: "database" })).toBe(false);
    expect(isResourceRecord({ group_name: "", storage_mode: "database" })).toBe(false);
    expect(isResourceRecord({ group_name: "  ", storage_mode: undefined })).toBe(false);
  });
});

// resourceTextPreviewPath：资源文本预览取材的唯一判定（资源卡 / 径向条目
// 共用）。回归锚点：详情页编辑保存会把记录 type 从 file 转为 text（content
// 存全文、resource_path 不变），消费方若以 type === "file" 自行判定，编辑过
// 的 .txt 卡片就只剩 180 字摘要——预览必须认 backing 文件而非 type。
describe("resourceTextPreviewPath", () => {
  const fileRecord = (overrides: Partial<Record<string, unknown>>) =>
    ({
      type: "file",
      content: "C:/库/分镜提词/厂里传疯了.txt",
      resource_path: "C:/库/分镜提词/厂里传疯了.txt",
      storage_mode: "resource",
      ...overrides,
    }) as never as Parameters<typeof resourceTextPreviewPath>[0];

  it("returns the backing path for file-backed text resources", () => {
    expect(resourceTextPreviewPath(fileRecord({}))).toBe("C:/库/分镜提词/厂里传疯了.txt");
    expect(resourceTextPreviewPath(fileRecord({ resource_path: "" }))).toBe(
      "C:/库/分镜提词/厂里传疯了.txt",
    );
  });

  it("still resolves edited records whose type was demoted to text", () => {
    const edited = fileRecord({
      type: "text",
      content: "参考图片1中的女工形象……".repeat(20),
      resource_path: "C:/库/分镜提词/工厂都传疯了.txt",
    });
    expect(resourceTextPreviewPath(edited)).toBe("C:/库/分镜提词/工厂都传疯了.txt");
  });

  it("returns null for plain text resources without a backing file", () => {
    expect(
      resourceTextPreviewPath(fileRecord({ type: "text", content: "正文", resource_path: "" })),
    ).toBeNull();
    expect(
      resourceTextPreviewPath(fileRecord({ type: "text", content: "正文", resource_path: undefined })),
    ).toBeNull();
  });

  it("returns null for non-text media files", () => {
    expect(
      resourceTextPreviewPath(fileRecord({ content: "C:/库/01.png", resource_path: "C:/库/01.png" })),
    ).toBeNull();
    expect(
      resourceTextPreviewPath(
        fileRecord({ content: "C:/库/01.mp4", resource_path: "C:/库/01.mp4" }),
      ),
    ).toBeNull();
  });

  it("returns null for non-resource records", () => {
    expect(resourceTextPreviewPath(fileRecord({ storage_mode: "database" }))).toBeNull();
  });
});

// recordMatchesCategory：类别过滤的唯一实现（主窗口 / 径向菜单 / store
// 共用）。回归锚点：收藏上线时各窗口的内联副本漏改，径向菜单成为盲区。
import {
  matchesResourceGroup,
  recordMatchesCategory,
  RECORD_CATEGORY_KEYS,
} from "./records";

describe("recordMatchesCategory", () => {
  const record = (overrides: Partial<Record<string, unknown>>) =>
    ({
      id: "r1",
      type: "text",
      content: "hello",
      storage_mode: "database",
      pinned: false,
      ...overrides,
    }) as never as Parameters<typeof recordMatchesCategory>[0];

  it("matches non-resource records for type categories", () => {
    expect(recordMatchesCategory(record({}), "text")).toBe(true);
    expect(recordMatchesCategory(record({ type: "link" }), "text")).toBe(false);
  });

  it("favorites matches pinned non-resource records only", () => {
    expect(recordMatchesCategory(record({ pinned: true }), "favorites")).toBe(true);
    expect(recordMatchesCategory(record({ pinned: false }), "favorites")).toBe(false);
    expect(recordMatchesCategory(record({ pinned: true, storage_mode: "resource" }), "favorites")).toBe(false);
  });

  it("all excludes resources; resources matches by group", () => {
    expect(recordMatchesCategory(record({}), "all")).toBe(true);
    expect(recordMatchesCategory(record({ storage_mode: "resource" }), "all")).toBe(false);
    expect(
      recordMatchesCategory(record({ storage_mode: "resource", resource_folder: "组/子组" }), "resources", "组"),
    ).toBe(true);
    expect(
      recordMatchesCategory(record({ storage_mode: "resource", resource_folder: "其他" }), "resources", "组"),
    ).toBe(false);
    expect(
      recordMatchesCategory(record({ storage_mode: "resource" }), "resources", null),
    ).toBe(true);
  });

  it("exposes the canonical category key order shared by all surfaces", () => {
    expect([...RECORD_CATEGORY_KEYS]).toEqual(["all", "favorites", "text", "image", "link", "file"]);
  });
});

describe("matchesResourceGroup", () => {
  const record = (folder?: string) =>
    ({ resource_folder: folder, resource_group: folder }) as never as Parameters<typeof matchesResourceGroup>[0];

  it("null group matches everything; empty group matches ungrouped only", () => {
    expect(matchesResourceGroup(record("组"), null)).toBe(true);
    expect(matchesResourceGroup(record(""), "")).toBe(true);
    expect(matchesResourceGroup(record("组"), "")).toBe(false);
  });

  it("matches nested folders under the group", () => {
    expect(matchesResourceGroup(record("组/子组"), "组")).toBe(true);
    expect(matchesResourceGroup(record("组员"), "组")).toBe(false);
  });
});

// 多选批量粘贴的单条归类：任意格式组合都能归并为「文本 + 文件列表」
// 两条通道（用户需求：不分格式全选必可粘贴）。回归锚点：旧路由只认
// 纯文本/纯文件两个组合，混合选区直接报 incompatible 错误退化逐条粘贴。
import { classifyMultiPastePhrase, classifyMultiPasteRecord } from "./records";

describe("classifyMultiPasteRecord", () => {
  const record = (overrides: Record<string, unknown>) =>
    ({ storage_mode: "database", ...overrides }) as never as Parameters<typeof classifyMultiPasteRecord>[0];

  it("classifies database text and link records as text", () => {
    expect(classifyMultiPasteRecord(record({ type: "text", content: "正文" }))).toBe("text");
    expect(classifyMultiPasteRecord(record({ type: "link", content: "https://a.b" }))).toBe("text");
  });

  it("classifies file-backed text resources (.md/.json) as text", () => {
    expect(classifyMultiPasteRecord(record({
      type: "file",
      content: "库/设计.md",
      storage_mode: "resource",
      resource_kind: "text",
    }))).toBe("text");
    expect(classifyMultiPasteRecord(record({
      type: "file",
      content: "库/配置.json",
      storage_mode: "resource",
      resource_kind: "text",
    }))).toBe("text");
  });

  it("classifies files, videos, audios and images as file", () => {
    expect(classifyMultiPasteRecord(record({ type: "file", content: "C:/a/报告.docx" }))).toBe("file");
    expect(classifyMultiPasteRecord(record({ type: "file", content: "C:/v/演示.mp4" }))).toBe("file");
    expect(classifyMultiPasteRecord(record({ type: "file", content: "C:/a/配乐.mp3" }))).toBe("file");
    // 剪切板图片记录多选时以文件身份贴出（单条粘贴仍走位图通道，不经此分类）
    expect(classifyMultiPasteRecord(record({ type: "image", content: "C:/stash/截图.png" }))).toBe("file");
    expect(classifyMultiPasteRecord(record({
      type: "file",
      content: "库/渲染.mov",
      storage_mode: "resource",
      resource_kind: "video",
    }))).toBe("file");
  });

  it("keeps stash records (text with embedded images) unmergeable for the per-item fallback", () => {
    expect(classifyMultiPasteRecord(record({
      type: "text",
      content: "说明 [Image #1]",
      has_images: true,
    }))).toBe("unmergeable");
  });
});

describe("classifyMultiPastePhrase", () => {
  it("classifies text phrases as text and file phrases (incl. images) as file", () => {
    expect(classifyMultiPastePhrase({ input_type: "text" })).toBe("text");
    expect(classifyMultiPastePhrase({ input_type: "file" })).toBe("file");
  });
});

// stashRecordEditable：新建窗口「已有内容」下拉的可编辑判定。回归锚点：
// 下拉曾按 type==='text'||'link' 过滤，把启动归一为 type='file' 的全部
// 文本资源滤成恒空——文件承载文本必须纳入，媒体/缺失文件必须排除。
import { stashRecordEditable } from "./records";

describe("stashRecordEditable", () => {
  const resourceRecord = (overrides: Partial<Record<string, unknown>>) =>
    ({
      type: "file",
      content: "C:/库/分镜提示词/登录页分镜.md",
      resource_path: "C:/库/分镜提示词/登录页分镜.md",
      storage_mode: "resource",
      ...overrides,
    }) as never as Parameters<typeof stashRecordEditable>[0];

  it("includes file-backed text resources (normalized type=file, content=path)", () => {
    expect(stashRecordEditable(resourceRecord({}))).toBe(true);
    expect(stashRecordEditable(resourceRecord({ resource_kind: "text" }))).toBe(true);
  });

  it("includes database text/link records", () => {
    expect(
      stashRecordEditable(resourceRecord({ type: "text", content: "正文", resource_path: "" })),
    ).toBe(true);
    expect(stashRecordEditable(resourceRecord({ type: "link", resource_path: "" }))).toBe(true);
  });

  it("includes fresh resource text records saved this session (type=text with file)", () => {
    expect(
      stashRecordEditable(
        resourceRecord({ type: "text", content: "正文全文", resource_path: "C:/库/新建.txt" }),
      ),
    ).toBe(true);
  });

  it("excludes media files and non-text plain files", () => {
    expect(stashRecordEditable(resourceRecord({ resource_kind: "video" }))).toBe(false);
    expect(stashRecordEditable(resourceRecord({ resource_kind: "image" }))).toBe(false);
    expect(
      stashRecordEditable(resourceRecord({ content: "C:/库/素材包.zip", resource_path: "C:/库/素材包.zip" })),
    ).toBe(false);
  });

  it("excludes records whose backing file went missing", () => {
    expect(stashRecordEditable(resourceRecord({ resource_missing: true }))).toBe(false);
    // 纯 DB 文本不受 missing 标记影响（该标记只属于文件承载记录）。
    expect(
      stashRecordEditable(
        resourceRecord({ type: "text", content: "正文", resource_path: "", resource_missing: true }),
      ),
    ).toBe(false);
  });

  it("excludes database file records (clipboard mode copied files)", () => {
    expect(
      stashRecordEditable(
        resourceRecord({ storage_mode: "database", content: "C:/tmp/报告.pdf", resource_path: "C:/tmp/报告.pdf" }),
      ),
    ).toBe(false);
  });
});

// 附件 token 占位化（显示面统一替换）：弹窗保存的记录以字面
// [Image|Video|File #N] 落库、监控图文暂存以 \uFFFC 落库——卡片标题/
// 紧凑条正文/摘要渲染原文，序列化标记不得外漏。回归锚点：摘要曾只替换
// \uFFFC 与视频/文件 token，字面 [Image #N] 原样漏出。
describe("replaceStashAttachmentTokens", () => {
  it("replaces both placeholder forms for all three token families", () => {
    expect(replaceStashAttachmentTokens("文\uFFFC案[Video #1]尾[File #2]头[Image #3]", {
      image: "图片",
      video: "视频",
      file: "文件",
    })).toBe("文[图片]案[视频]尾[文件]头[图片]");
  });

  it("replaces hand-typed tokens at any number (family-wide, matching video/file treatment)", () => {
    const plain = "普通正文，提到 [Image #5] 字样";
    expect(replaceStashAttachmentTokens(plain, { image: "图片", video: "视频", file: "文件" }))
      .toBe("普通正文，提到 [图片] 字样");
  });
});

describe("recordDisplayName token placeholderization", () => {
  it("placeholderizes stash text content and honours locale words", () => {
    expect(recordDisplayName(
      { type: "text", content: "文\uFFFC案[Video #1]尾[File #1][Image #2]" },
      "图片",
      { videoPlaceholder: "Video", filePlaceholder: "File" },
    )).toBe("文[图片]案[Video]尾[File][图片]");
  });

  it("leaves api-key preview and file names untouched", () => {
    expect(recordDisplayName(
      { type: "text", content: "正文", is_api_key: true, key_preview: "sk-…abc" },
      "图片",
    )).toBe("sk-…abc");
    expect(recordDisplayName({ type: "file", content: "C:/tmp/材料.zip" }, "图片")).toBe("材料.zip");
  });
});

describe("getResourceSummary token placeholderization", () => {
  it("covers literal image tokens (dialog-saved records) and locale placeholders", () => {
    expect(getResourceSummary(
      { type: "text", content: "文[Image #1]案[Video #1]尾[File #1]末" },
      "图片",
      { videoPlaceholder: "Video", filePlaceholder: "File" },
    )).toBe("文[图片]案[Video]尾[File]末");
  });

  it("keeps image-token records text-editable-blocked via has_images semantics", () => {
    // 简单文本框编辑门槛由 has_images（=有附件）承接，纯函数这里只锚定
    // recordTextEditable 对无附件纯文本放行。
    expect(recordTextEditable({ type: "text", group_name: "", storage_mode: "database", has_images: false })).toBe(true);
    expect(recordTextEditable({ type: "text", group_name: "", storage_mode: "database", has_images: true })).toBe(false);
  });
});
