// @vitest-environment jsdom
// 胶囊编辑器纯函数层单测：构造/序列化往返、锚点剥离、token 还原、
// 块边界换行、草稿偏移映射（查找选区定位的数据基础）。
import { describe, expect, it } from "vitest";
import {
  buildMarkdownEditorContent,
  serializeMarkdownEditor,
  walkMarkdownEditor,
} from "./resourceMarkdownEditorOps";

const MD = "开场正文。\n![截图 1](.copy-creator/attachments/tx/image-1.png)\n中段说明。\n[视频 1](mock-clip.mp4)尾部文字。\n[附件 1](参考材料.zip)";

describe("buildMarkdownEditorContent + serializeMarkdownEditor", () => {
  it("往返一致：构造后序列化 = 原文（token 逐字节还原）", () => {
    const el = document.createElement("div");
    buildMarkdownEditorContent(el, MD, "分镜提示词/登录页分镜.md");
    expect(serializeMarkdownEditor(el)).toBe(MD);
  });

  it("媒体 token 渲染为不可编辑胶囊（data-ref-token 携带原文）", () => {
    const el = document.createElement("div");
    buildMarkdownEditorContent(el, MD);
    const capsules = el.querySelectorAll<HTMLElement>("button.media-ref-capsule");
    expect(capsules.length).toBe(3);
    expect(capsules[0].dataset.refToken).toBe("![截图 1](.copy-creator/attachments/tx/image-1.png)");
    expect(capsules[0].querySelector(".media-ref-capsule-label")?.textContent).toBe("[Image #1]");
    expect(capsules[1].querySelector(".media-ref-capsule-label")?.textContent).toBe("[Video #1]");
    expect(capsules[2].querySelector(".media-ref-capsule-label")?.textContent).toBe("[File #1]");
    expect(capsules[0].contentEditable).toBe("false");
  });

  it("相邻胶囊之间插入零宽锚点，序列化时剥离", () => {
    const el = document.createElement("div");
    const md = "![截图 1](a.png)![截图 2](b.png)";
    buildMarkdownEditorContent(el, md);
    // 结构：锚点 + 胶囊 + 锚点 + 胶囊 + 锚点（首尾都有，caret 可落）
    expect(el.childNodes.length).toBe(5);
    expect(serializeMarkdownEditor(el)).toBe(md);
  });

  it("无引用的纯文本整段原样（不切段）", () => {
    const el = document.createElement("div");
    buildMarkdownEditorContent(el, "第一行\n第二行\n\n第四行");
    expect(el.childNodes.length).toBe(1);
    expect(serializeMarkdownEditor(el)).toBe("第一行\n第二行\n\n第四行");
  });

  it("用户按 Enter 产生的 DIV 块按块边界补换行；胶囊被删除即 token 消失", () => {
    const el = document.createElement("div");
    buildMarkdownEditorContent(el, MD);
    // 模拟 Enter 分段（浏览器在 caret 处切开文本节点并插入 <div>）：
    // 前段文本不含换行、块边界由序列化补 \n
    el.textContent = "";
    const first = document.createTextNode("开场正文。");
    const block = document.createElement("div");
    block.textContent = "新起一段";
    el.append(first, block);
    expect(serializeMarkdownEditor(el)).toBe("开场正文。\n新起一段");

    // 删除胶囊（模拟 Backspace）：对应 token 从序列化结果消失
    buildMarkdownEditorContent(el, MD);
    el.querySelector("button.media-ref-capsule")?.remove();
    expect(serializeMarkdownEditor(el)).not.toContain("![截图 1]");
    expect(serializeMarkdownEditor(el)).toContain("[视频 1](mock-clip.mp4)");
  });

  it("草稿偏移映射：文本区映射到文本节点位置、token 区间为 null 且长度一致", () => {
    const el = document.createElement("div");
    buildMarkdownEditorContent(el, MD);
    const { text, map } = walkMarkdownEditor(el);
    expect(text).toBe(MD);
    expect(map.length).toBe(MD.length);
    // 开场正文第一个字：映射到 el 首个文本节点 offset 0
    expect(map[0]).toEqual({ node: el.firstChild, offset: 0 });
    // token 区间（image token 起点）为 null
    const tokenStart = MD.indexOf("![截图 1]");
    expect(map[tokenStart]).toBeNull();
    // token 结束后的「中段说明」恢复文本映射
    const afterToken = tokenStart + "![截图 1](.copy-creator/attachments/tx/image-1.png)".length;
    expect(map[afterToken]).not.toBeNull();
  });
});
