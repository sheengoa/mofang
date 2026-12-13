// @vitest-environment jsdom
// ResourceFileTextBody 回归：文件承载 .md 的图片/视频/附件引用渲染为
// 与新建窗口同族的引用胶囊（编号按出现顺序分族重计），段落流内联跟随
// 文本（token 无换行不拆行），点击开完整预览灯箱；纯文本路径零回归；
// 混排态标注分段以段原始偏移换算。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../../i18n";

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

// 视频抽帧在 jsdom 无解码器（事件永不回调），打桩立即返回 null——胶囊
// 退 mask 图标占位，测试聚焦胶囊/灯箱结构本身。
vi.mock("../../../domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: vi.fn(async () => null),
  captureVideoPosterFrame: vi.fn(async () => null),
}));

import { ResourceFileTextBody } from "./ResourceFileTextBody";
import type { ResourceAnnotation } from "../../../domain/annotations";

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
};

const MARKDOWN_PATH = "C:/库/两条.md";
// "前" = 1 字符；"![截图 1](.a.png)" = 14 字符；随后文本起于 15。
const REFX_LEN = "![截图 1](.a.png)".length;

describe("ResourceFileTextBody", () => {
  beforeEach(() => {
    invokeMock.mockClear();
  });

  afterEach(cleanup);

  it("纯文本（无引用）走原分块渲染：无胶囊、无混排容器标记", () => {
    const { container } = render(
      <ResourceFileTextBody content={"第一行\n第二行"} markdownPath={MARKDOWN_PATH} {...baseProps} />,
    );
    expect(container.querySelector(".resource-detail-text-chunks.mixed")).toBeNull();
    expect(container.querySelector(".media-ref-capsule")).toBeNull();
    const chunk = container.querySelector(".resource-detail-text-chunk")!;
    expect(chunk.getAttribute("data-chunk-start")).toBe("0");
    expect(chunk.textContent).toContain("第一行\n第二行");
  });

  it("图片引用渲染为胶囊，点击开完整预览灯箱（原图 media URL 指向解析后的绝对路径）", async () => {
    const { container } = render(
      <ResourceFileTextBody
        content={"开场![截图 1](.copy-creator/attachments/tx/image-1.png)结尾"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
      />,
    );
    expect(container.querySelector(".resource-detail-text-chunks.mixed")).toBeTruthy();
    const capsule = container.querySelector<HTMLElement>(".media-ref-capsule.is-image")!;
    expect(capsule).toBeTruthy();
    expect(capsule.querySelector(".media-ref-capsule-label")?.textContent).toBe("[Image #1]");
    const runs = container.querySelectorAll<HTMLElement>(".resource-detail-md-run");
    expect(runs[0].textContent).toBe("开场");
    expect(runs[0].getAttribute("data-chunk-start")).toBe("0");
    expect(runs[1].textContent).toBe("结尾");
    fireEvent.click(capsule);
    const dialog = await screen.findByRole("dialog");
    const image = await waitFor(() => {
      const node = dialog.querySelector<HTMLImageElement>(".media-ref-preview-img");
      expect(node?.tagName).toBe("IMG");
      return node!;
    });
    expect(image.src).toContain(encodeURIComponent("C:/库/.copy-creator/attachments/tx/image-1.png"));
    fireEvent.click(dialog);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  });

  it("视频引用渲染为视频胶囊，点击开播放器灯箱（文件名条 + video 元素）", async () => {
    const { container } = render(
      <ResourceFileTextBody
        content={"前[视频 1](.copy-creator/attachments/tx/demo.mp4)后"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
      />,
    );
    const capsule = container.querySelector<HTMLElement>(".media-ref-capsule.is-video")!;
    expect(capsule.querySelector(".media-ref-capsule-label")?.textContent).toBe("[Video #1]");
    fireEvent.click(capsule);
    const dialog = await screen.findByRole("dialog");
    expect(dialog.querySelector(".media-ref-preview-video-name")?.textContent).toBe("demo.mp4");
    await waitFor(() => {
      expect(dialog.querySelector("video")).toBeTruthy();
    });
  });

  it("附件引用渲染为文件胶囊（原名进 tooltip），双引用间文本偏移正确", () => {
    const { container } = render(
      <ResourceFileTextBody
        content={"前![截图 1](.a.png)中[附件 1](.copy-creator/attachments/tx/材料.zip)后"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
      />,
    );
    const file = container.querySelector<HTMLElement>(".media-ref-capsule.is-file")!;
    expect(file.querySelector(".media-ref-capsule-label")?.textContent).toBe("[File #1]");
    expect(file.getAttribute("title")).toContain("材料.zip");
    expect(file.getAttribute("title")).toContain("C:/库/.copy-creator/attachments/tx/材料.zip");
    const runs = Array.from(container.querySelectorAll<HTMLElement>(".resource-detail-md-run"));
    expect(runs.map((run) => run.textContent)).toEqual(["前", "中", "后"]);
  });

  it("多引用按出现顺序分族重编号（编号不取 md 自带序号）", () => {
    const { container } = render(
      <ResourceFileTextBody
        content={"[视频 2](.b.mp4)中[附件 3](.c.zip)尾[视频 5](.d.mp4)"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
      />,
    );
    const labels = Array.from(
      container.querySelectorAll<HTMLElement>(".media-ref-capsule .media-ref-capsule-label"),
    ).map((label) => label.textContent);
    expect(labels).toEqual(["[Video #1]", "[File #1]", "[Video #2]"]);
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
    const run = marked.closest("[data-chunk-start]")!;
    expect(Number(run.getAttribute("data-chunk-start"))).toBe(1 + REFX_LEN);
  });

  it("单图 md 文档直出原图（不渲染胶囊），点击开灯箱", async () => {
    const { container } = render(
      <ResourceFileTextBody
        content={"![截图 1](mock-image.png)"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
      />,
    );
    await waitFor(() => {
      expect(container.querySelector("img.resource-detail-md-single-image")).toBeTruthy();
    });
    expect(container.querySelector(".media-ref-capsule")).toBeNull();
    // 点击原图 → 灯箱（与混排胶囊同一预览目标）。
    fireEvent.click(container.querySelector("img.resource-detail-md-single-image")!);
    await waitFor(() => {
      expect(document.querySelector(".image-lightbox")).toBeTruthy();
    });
  });

  it("单视频 md 文档直出内联播放器（不渲染胶囊）", async () => {
    const { container } = render(
      <ResourceFileTextBody
        content={"[视频 1](mock-clip.mp4)"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
      />,
    );
    // 播放器元素随媒体地址解析异步挂载。
    await waitFor(() => {
      expect(container.querySelector(".resource-detail-md-single-media video")).toBeTruthy();
    });
    expect(container.querySelector(".media-ref-capsule")).toBeNull();
  });

  it("截断提示按 props 渲染", () => {
    render(
      <ResourceFileTextBody
        content={"纯文本"}
        markdownPath={MARKDOWN_PATH}
        {...baseProps}
        truncated
      />,
    );
    expect(screen.getByRole("note")).toBeTruthy();
  });
});
