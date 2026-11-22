// @vitest-environment jsdom
// InlineTextFilePreview 卡片流渲染回归：.md 内容含引用时切段为段落流 +
// 引用胶囊（与详情页/新建窗口同族，卡片预览与正文始终一致）；无引用回退
// 纯文本 <pre>（零行为变化）；markdownPath 未传（剪藏/快捷输入变体）不做
// 解析，引用语法原样。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render } from "@testing-library/react";
import "../i18n";

const invokeMock = vi.fn(async (cmd: string): Promise<unknown> => {
  if (cmd === "get_media_server_origin") {
    return { origin: "http://127.0.0.1:9", token: "test-token" };
  }
  return "";
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => {
    void args;
    return invokeMock(cmd);
  },
}));

vi.mock("../domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: vi.fn(async () => null),
  captureVideoPosterFrame: vi.fn(async () => null),
}));

import { InlineTextFilePreview } from "./InlinePreview";

const MD_CONTENT = "开场![截图 1](.copy-creator/attachments/tx/i.png)中间[附件 1](.copy-creator/attachments/tx/a.zip)尾";

describe("InlineTextFilePreview（卡片 .md 流渲染）", () => {
  beforeEach(() => {
    invokeMock.mockClear();
  });

  afterEach(cleanup);

  it("有引用：段落流 + 胶囊（分族编号），文本与胶囊同行", async () => {
    invokeMock.mockImplementation(async (cmd: string): Promise<unknown> => {
      if (cmd === "get_media_server_origin") {
        return { origin: "http://127.0.0.1:9", token: "test-token" };
      }
      if (cmd === "read_resource_text_preview") {
        return { content: MD_CONTENT, truncated: false };
      }
      return "";
    });
    const { container } = render(
      <InlineTextFilePreview
        resourcePath="C:/库/两条.md"
        markdownPath="C:/库/两条.md"
      />,
    );
    await vi.waitFor(() => {
      expect(container.querySelector(".inline-text-file-preview.is-flow")).toBeTruthy();
    });
    const labels = Array.from(
      container.querySelectorAll<HTMLElement>(".media-ref-capsule .media-ref-capsule-label"),
    ).map((label) => label.textContent);
    expect(labels).toEqual(["[Image #1]", "[File #1]"]);
    // token 无换行 → 单行内联：文本 run 与胶囊是同一行容器的直接子节点。
    const line = container.querySelector<HTMLElement>(".inline-md-line")!;
    const children = Array.from(line.children).map((node) => node.className || node.tagName);
    expect(children).toEqual(["inline-md-run", "media-ref-capsule is-image", "inline-md-run", "media-ref-capsule is-file", "inline-md-run"]);
    expect(line.querySelector(".inline-md-run")?.textContent).toBe("开场");
  });

  it("无引用：回退纯文本 <pre>（零行为变化）", async () => {
    invokeMock.mockImplementation(async (cmd: string): Promise<unknown> => {
      if (cmd === "get_media_server_origin") {
        return { origin: "http://127.0.0.1:9", token: "test-token" };
      }
      if (cmd === "read_resource_text_preview") {
        return { content: "第一行\n第二行", truncated: false };
      }
      return "";
    });
    const { container } = render(
      <InlineTextFilePreview
        resourcePath="C:/库/notes.txt"
        markdownPath="C:/库/notes.txt"
      />,
    );
    await vi.waitFor(() => {
      expect(container.querySelector("pre.inline-text-file-preview")?.textContent).toContain("第二行");
    });
    expect(container.querySelector(".inline-text-file-preview.is-flow")).toBeNull();
    expect(container.querySelector(".media-ref-capsule")).toBeNull();
  });

  it("markdownPath 未传（剪藏/快捷输入变体）：引用语法原样，不解析", async () => {
    invokeMock.mockImplementation(async (cmd: string): Promise<unknown> => {
      if (cmd === "get_media_server_origin") {
        return { origin: "http://127.0.0.1:9", token: "test-token" };
      }
      if (cmd === "read_resource_text_preview") {
        return { content: MD_CONTENT, truncated: false };
      }
      return "";
    });
    const { container } = render(
      <InlineTextFilePreview resourcePath="C:/库/plain.md" />,
    );
    await vi.waitFor(() => {
      expect(container.querySelector("pre.inline-text-file-preview")?.textContent).toContain("![截图 1]");
    });
    expect(container.querySelector(".media-ref-capsule")).toBeNull();
  });
});
