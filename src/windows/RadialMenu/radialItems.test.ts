// 搜索过滤守卫：filterItemsByQuery 是径向菜单三 tab 共用的关键词收口，
// 语义漂移会让「A 界面搜得到、B 界面搜不到」（同收藏上线时的事故形态）。
import { describe, expect, it } from "vitest";
import { filterItemsByQuery, radialLocalSearchQuery } from "./radialItems";
import type { RadialItem } from "./radialShared";

const item = (overrides: Partial<RadialItem>): RadialItem => ({
  id: overrides.id ?? "id",
  content: overrides.content ?? "",
  type: "text",
  previewAvailable: false,
  dragKind: "none",
  dragSource: "clipboard",
  ...overrides,
});

describe("filterItemsByQuery（径向菜单搜索）", () => {
  const items = [
    item({ id: "a", content: "提示词模板 · 主图生成" }),
    item({ id: "b", content: "口播稿正文", title: "带货脚本备注" }),
    item({ id: "c", content: "主图_白色背景.png", resourceSummary: "产品摄影提示词集" }),
    item({ id: "d", content: "主图_暗色.png" }),
  ];

  it("空词返回同一数组（不触发下游 memo 抖动）", () => {
    const src: RadialItem[] = [items[0]];
    expect(filterItemsByQuery(src, "")).toBe(src);
    expect(filterItemsByQuery(src, "   ")).toBe(src);
  });

  it("大小写不敏感子串匹配主文本", () => {
    expect(filterItemsByQuery(items, "提示词").map((i) => i.id)).toEqual(["a", "c"]);
    expect(filterItemsByQuery(items, "PNG").map((i) => i.id)).toEqual(["c", "d"]);
  });

  it("兼及备注 title 与资源摘要 resourceSummary", () => {
    expect(filterItemsByQuery(items, "带货脚本").map((i) => i.id)).toEqual(["b"]);
    expect(filterItemsByQuery(items, "摄影").map((i) => i.id)).toEqual(["c"]);
  });

  it("无命中返回空数组", () => {
    expect(filterItemsByQuery(items, "不存在")).toEqual([]);
  });
});

describe("radialLocalSearchQuery（剪藏/资源搜索透传后端，本地只过滤短语）", () => {
  it("剪藏/资源 tab 归空——后端已过滤，本地二次过滤会误删仅文件正文命中的条目", () => {
    expect(radialLocalSearchQuery("clipboard", "你好")).toBe("");
    expect(radialLocalSearchQuery("resources", "你好")).toBe("");
  });

  it("快捷输入短语保持本地过滤（list_phrases 返回全文）", () => {
    expect(radialLocalSearchQuery("phrases", "你好")).toBe("你好");
  });

  it("原词透传不 trim（trim 职责在后端搜索链路调用方）", () => {
    expect(radialLocalSearchQuery("phrases", "  你好  ")).toBe("  你好  ");
  });
});
