// @vitest-environment jsdom
// 标记胶囊形态回归：[Image #N]/[File #N] 标记 = 小缩略位 + 编号 label——
// 图片解析后缩略位换真实 dataUrl 缩略；重编号（删除中间标记）只改 label、
// 缩略元素存活；序列化不受影响（保存占位符仍按编号配对）。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, waitFor } from "@testing-library/react";
import "../../i18n";

// 视频抽帧在 jsdom 无解码器（事件永不回调），打桩立即返回 null——标记
// 缩略保持 mask 图标占位，测试聚焦标记/序列化契约本身。
vi.mock("..domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: vi.fn(async () => null),
  captureVideoPosterFrame: vi.fn(async () => null),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: vi.fn(async () => ""),
}));

import StashEditor from "./StashEditor";

// jsdom 不实现 innerText（StashEditor 摘要逻辑依赖），用 textContent 等价替身。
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
  initialImages: [],
  initialVideos: [],
  placeholder: "",
  previewAlt: "图片预览",
  closePreviewLabel: "关闭预览",
  filePreviewLabels: {
    alt: "文件预览",
    open: "用系统应用打开",
    truncated: "大文件仅显示前 1 MB",
    readError: "无法读取文件内容",
    loading: "加载中…",
  },
  onImageError: () => {},
};

const renderEditor = (
  props: Partial<React.ComponentProps<typeof StashEditor>> = {},
  onChange: (content: string, images: unknown[], files: unknown[]) => void = () => {},
) => {
  const { container } = render(
    <StashEditor
      initialContent=""
      initialImages={[]}
      initialVideos={[]}
      initialFiles={[]}
      placeholder=""
      previewAlt="图片预览"
      closePreviewLabel="关闭预览"
      filePreviewLabels={baseProps.filePreviewLabels}
      onChange={onChange}
      onImageError={() => {}}
      {...props}
    />,
  );
  return container.querySelector<HTMLElement>(".clipboard-create-editor")!;
};

describe("StashEditor 标记胶囊", () => {
  beforeEach(() => {
    vi.clearAllMocks();
  });

  afterEach(cleanup);

  it("文件标记 = 图标缩略位 + 编号 label，tooltip 保留原名", () => {
    const editor = renderEditor({
      initialContent: "[File #1]",
      initialFiles: [{ id: "f1", name: "材料.zip", sourcePath: "C:/tmp/材料.zip" }],
    });
    const marker = editor.querySelector<HTMLElement>(".clipboard-create-file-marker")!;
    expect(marker.querySelector(".clipboard-create-marker-label")?.textContent).toBe("[File #1]");
    expect(marker.querySelector(".clipboard-create-marker-thumb")).toBeTruthy();
    expect(marker.getAttribute("title")).toBe("材料.zip");
  });

  it("图片标记解析后缩略位为真实 dataUrl 缩略", () => {
    const editor = renderEditor({
      initialContent: "[Image #1]",
      initialImages: [{ id: "i1", dataUrl: "data:image/png;base64,QUJD", sourcePath: "C:/tmp/a.png" }],
      initialVideos: [],
    });
    const img = editor.querySelector<HTMLImageElement>(
      ".clipboard-create-image-marker .clipboard-create-marker-thumb img",
    )!;
    expect(img.src).toBe("data:image/png;base64,QUJD");
    expect(editor.querySelector(".clipboard-create-image-marker .clipboard-create-marker-label")?.textContent).toBe(
      "[Image #1]",
    );
  });

  it("删除中间标记重编号：只改 label，缩略元素存活，序列化按新编号", async () => {
    const onChange = vi.fn();
    const editor = renderEditor(
      {
        initialContent: "[File #1][File #2][File #3]",
        initialFiles: [
          { id: "f1", name: "一.zip", sourcePath: "C:/tmp/一.zip" },
          { id: "f2", name: "二.zip", sourcePath: "C:/tmp/二.zip" },
          { id: "f3", name: "三.zip", sourcePath: "C:/tmp/三.zip" },
        ],
      },
      onChange,
    );
    // 删除第一个标记（模拟 Backspace 删除后的 DOM 终态），输入事件触发重编号。
    editor.querySelector<HTMLElement>(".clipboard-create-file-marker")!.remove();
    fireEvent.input(editor);

    const labels = Array.from(
      editor.querySelectorAll<HTMLElement>(".clipboard-create-file-marker .clipboard-create-marker-label"),
    ).map((label) => label.textContent);
    expect(labels).toEqual(["[File #1]", "[File #2]"]);
    // 缩略位在重编号后依然存活（未被 textContent 重写抹掉）。
    expect(editor.querySelectorAll(".clipboard-create-file-marker .clipboard-create-marker-thumb").length).toBe(2);
    // 序列化正文（保存占位符契约）按新编号输出。
    await waitFor(() => {
      const saveCall = onChange.mock.calls.at(-1)?.[0] as string;
      expect(saveCall).toContain("[File #1]");
      expect(saveCall).toContain("[File #2]");
      expect(saveCall).not.toContain("[File #3]");
    });
  });

  it("视频标记：独立胶囊（胶片图标 + [Video #N]），tooltip 保留原名", () => {
    const editor = renderEditor({
      initialContent: "[Video #1]",
      initialVideos: [{ id: "v1", name: "成片.mp4", sourcePath: "C:/tmp/成片.mp4" }],
    });
    const marker = editor.querySelector<HTMLElement>(".clipboard-create-video-marker")!;
    expect(marker.querySelector(".clipboard-create-marker-label")?.textContent).toBe("[Video #1]");
    expect(marker.querySelector(".clipboard-create-marker-thumb")).toBeTruthy();
    expect(marker.getAttribute("title")).toBe("成片.mp4");
  });

  it("视频标记重编号只改 label，缩略元素存活，序列化按视频编号", async () => {
    const onChange = vi.fn();
    const editor = renderEditor(
      {
        initialContent: "[Video #1][Video #2][Video #3]",
        initialVideos: [
          { id: "v1", name: "一.mp4", sourcePath: "C:/tmp/一.mp4" },
          { id: "v2", name: "二.mp4", sourcePath: "C:/tmp/二.mp4" },
          { id: "v3", name: "三.mp4", sourcePath: "C:/tmp/三.mp4" },
        ],
      },
      onChange,
    );
    editor.querySelector<HTMLElement>(".clipboard-create-video-marker")!.remove();
    fireEvent.input(editor);

    const labels = Array.from(
      editor.querySelectorAll<HTMLElement>(".clipboard-create-video-marker .clipboard-create-marker-label"),
    ).map((label) => label.textContent);
    expect(labels).toEqual(["[Video #1]", "[Video #2]"]);
    expect(editor.querySelectorAll(".clipboard-create-video-marker .clipboard-create-marker-thumb").length).toBe(2);
    await waitFor(() => {
      const saveCall = onChange.mock.calls.at(-1)?.[0] as string;
      expect(saveCall).toContain("[Video #1]");
      expect(saveCall).toContain("[Video #2]");
      expect(saveCall).not.toContain("[Video #3]");
    });
  });
});
