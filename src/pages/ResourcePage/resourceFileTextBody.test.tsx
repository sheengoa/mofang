// @vitest-environment jsdom
// ResourceFileTextBody 回归：文件承载 .md 的图片/附件引用渲染为图文混排
// （历史缺陷：markdown 引用当纯文本原样显示，图片不可见）；纯文本路径
// 零回归；混排态标注分段以段原始偏移换算；图片点击走详情页灯箱回调。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../i18n";

const invokeMock = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
  // 参数仅在个别分支使用；此处收口避免未用形参告警。
  void args;
  if (cmd === "get_media_server_origin") {
    return { origin: "http://127.0.0.1:9", token: "test-token" };
  }
  return "";
});

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (cmd: string, args?: Record<string, unknown>) => invokeMock(cmd, args),
}));

import { ResourceFileTextBody } from "./ResourceFileTextBody";
import type { ResourceAnnotation } from "../../domain/annotations";

// jsdom 不实现 innerText（分块摘要逻辑依赖），用 textContent 等价替身。
Object.defineProperty(HTMLElement.prototype, "innerText", {
  get(this: HTMLElement) {
    return this.textContent ?? "";
  },
  configurable: true,
});

if (!globalThis.requestAnimationFrame) {
  globalThis.requestAnimationFrame = ((cb: FrameRequestCallback) => {
    cb(0);
    return 0;
  }) as typeof requestAnimationFrame;
}

const baseProps = {
  truncated: false,
  openExternalFailed: false,
  onOpenExternal: () => {},
  contentEditing: false,
  annotations: [] as ResourceAnnotation[],
  annSelection: null,
  toolbarRef: { current: null },
  annFeedback: null,
  applyAnnotation: () => {},
  clearAnnotationsInRange: () => {},
  copySelectedText: () => {},
  onImageZoom: () => {},
  lightboxSrc: null,
  onLightboxClose: () => {},
  imageAlt: "测试资源",
};

const MARKDOWN_PATH = "C:/库/两条.md";
// "前" = 1 字符；"![截图 1](.a.png)" = 14 字符；随后文本起于 15。
const REFX_LEN = "![截图 1](.a.png)".length;

describe("ResourceFileTextBody", () => {
  beforeEach(() => {
    invokeMock.mockClear();
  });

  afterEach(cleanup);

  it("纯文本（无引用）走原分块渲染：无图片、无混排容器标记", () => {
    const { container } = render(
      <ResourceFileTextBody content={"第一行\n第二行"} markdownPath={MARKDOWN_PATH} {...baseProps} />,
    );
    expect(container.querySelector(".resource-detail-text-chunks.mixed")).toBeNull();
    expect(container.querySelector(".resource-detail-md-image")).toBeNull();
    const chunk = container.querySelector(".resource-detail-text-chunk")!;
    expect(chunk.getAttribute("data-chunk-start")).toBe("0");
    expect(chunk.textContent).toContain("第一行\n第二行");
  });

  it("混排：图片引用渲染为可点击图片（media URL 指向解析后的绝对路径）", async () => {
    const onImageZoom = vi.fn();
    const { container } = render(
      <ResourceFileTextBody
        content={"开场![截图 1](.copy-creator/attachments/tx/image-1.png)结尾"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
        onImageZoom={onImageZoom}
      />,
    );
    expect(container.querySelector(".resource-detail-text-chunks.mixed")).toBeTruthy();
    const image = await waitFor(() => {
      const node = container.querySelector<HTMLImageElement>(".resource-detail-md-image");
      expect(node?.tagName).toBe("IMG");
      return node!;
    });
    expect(image.src).toContain(encodeURIComponent("C:/库/.copy-creator/attachments/tx/image-1.png"));
    fireEvent.click(image);
    expect(onImageZoom).toHaveBeenCalledWith(image.src);
    const chunks = container.querySelectorAll<HTMLElement>(".resource-detail-text-chunk");
    expect(chunks[0].textContent).toBe("开场");
    expect(chunks[0].getAttribute("data-chunk-start")).toBe("0");
    expect(chunks[1].textContent).toBe("结尾");
  });

  it("附件引用渲染编号胶囊（原名进 tooltip），双引用间文本偏移正确", () => {
    const { container } = render(
      <ResourceFileTextBody
        content={"前![截图 1](.a.png)中[附件 1](.copy-creator/attachments/tx/材料.zip)后"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
      />,
    );
    const file = container.querySelector<HTMLElement>(".resource-detail-md-file")!;
    expect(file.textContent).toBe("附件 1");
    expect(file.getAttribute("title")).toContain("材料.zip");
    expect(file.getAttribute("title")).toContain("C:/库/.copy-creator/attachments/tx/材料.zip");
    expect(file.querySelector(".resource-detail-md-file-icon")).toBeTruthy();
    const chunks = Array.from(container.querySelectorAll<HTMLElement>(".resource-detail-text-chunk"));
    expect(chunks.map((chunk) => chunk.textContent)).toEqual(["前", "中", "后"]);
  });

  it("混排态标注分段以段原始偏移换算（图片占用不挤偏移）", () => {
    const annotation: ResourceAnnotation = {
      id: "ann-1",
      recordId: "rec-1",
      start: 1 + REFX_LEN,
      length: 2,
      kind: "hl-y",
      anchorText: "目标",
      createdAt: "2026-11-21",
    };
    const { container } = render(
      <ResourceFileTextBody
        content={`前![截图 1](.a.png)目标文本`}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
        annotations={[annotation]}
      />,
    );
    const marked = container.querySelector<HTMLElement>(".ann.hl-y")!;
    expect(marked.textContent).toBe("目标");
    const chunk = marked.closest(".resource-detail-text-chunk")!;
    expect(Number(chunk.getAttribute("data-chunk-start"))).toBe(1 + REFX_LEN);
  });

  it("截断提示与灯箱按 props 渲染", () => {
    const onLightboxClose = vi.fn();
    render(
      <ResourceFileTextBody
        content={"纯文本"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
        truncated
        lightboxSrc="http://127.0.0.1:9/media?token=test-token&path=x"
        onLightboxClose={onLightboxClose}
      />,
    );
    expect(screen.getByRole("note")).toBeTruthy();
    const lightbox = screen.getByRole("dialog");
    expect(lightbox).toBeTruthy();
    fireEvent.click(lightbox);
    expect(onLightboxClose).toHaveBeenCalled();
  });
});
