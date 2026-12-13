// @vitest-environment jsdom
// 粘贴文件链路回归：资源管理器复制文件后 Ctrl+V——webview 事件出现文件
// 条目（kind="file"）即 invoke read_clipboard_file_paths 取路径，经
// classifyStashPaths 公共分流（可解码图片→占位流，其余→[File #N]），与
// 拖拽入口同逻辑；路径读不到退化插文本；纯文本粘贴不触发文件查询；
// clipboardData 全空先试文件再落图像兜底。编辑器域方法全部经 mock 收口，
// 其余与 stashFilePreview.test 同组合。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import "../../i18n";

const { invokeMock, getResourceFileThumbnailMock, authorizeExternalMediaMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  getResourceFileThumbnailMock: vi.fn(),
  authorizeExternalMediaMock: vi.fn(async () => undefined),
}));

// 视频抽帧在 jsdom 无解码器（事件永不回调），打桩立即返回 null——标记
// 缩略保持 mask 图标占位，测试聚焦标记/序列化契约本身。
vi.mock("..domain/videoPoster", () => ({
  loadSavedVideoPosterDataUrl: vi.fn(async () => null),
  captureVideoPosterFrame: vi.fn(async () => null),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("../../domain/mediaAssets", () => ({
  getResourceFileThumbnail: getResourceFileThumbnailMock,
  authorizeExternalMedia: authorizeExternalMediaMock,
  openResourceFile: vi.fn(async () => undefined),
  readStashTextPreview: vi.fn(async () => ({ content: "", truncated: false })),
}));

import StashEditor from "./StashEditor";

// jsdom 不实现 innerText（StashEditor 摘要逻辑依赖），用 textContent 等价替身。
Object.defineProperty(HTMLElement.prototype, "innerText", {
  get(this: HTMLElement) {
    return this.textContent ?? "";
  },
  configurable: true,
});

// jsdom 无 requestAnimationFrame：同步执行一帧，插入占位后的光标落位
// 立即生效（真实环境由渲染帧驱动）。
if (!globalThis.requestAnimationFrame) {
  globalThis.requestAnimationFrame = ((cb: FrameRequestCallback) => {
    cb(0);
    return 0;
  }) as typeof requestAnimationFrame;
}

const FILE_PREVIEW_LABELS = {
  alt: "文件预览",
  open: "用系统应用打开",
  truncated: "大文件仅显示前 1 MB",
  readError: "无法读取文件内容",
  loading: "加载中…",
};

interface ClipboardItemStub {
  kind: string;
  type: string;
  getAsFile: () => File | null;
}

const fileItem = (type = "Files"): ClipboardItemStub => ({
  kind: "file",
  type,
  getAsFile: () => null,
});

const firePaste = (editor: HTMLElement, items: ClipboardItemStub[], text: string, fileNames: string[] = []) => {
  const event = new Event("paste", { bubbles: true, cancelable: true }) as Event & {
    clipboardData: {
      items: ClipboardItemStub[];
      getData: (type: string) => string;
      files: Array<{ name: string }>;
    };
  };
  event.clipboardData = {
    items,
    files: fileNames.map((name) => ({ name })),
    getData: (type: string) => (type === "text/plain" ? text : ""),
  };
  editor.dispatchEvent(event);
};

const renderEditor = (
  onChange: (content: string, images: unknown[], files: unknown[]) => void,
  onImageError: () => void = () => {},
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
      filePreviewLabels={FILE_PREVIEW_LABELS}
      onChange={onChange}
      onImageError={onImageError}
    />,
  );
  return container.querySelector<HTMLElement>(".clipboard-create-editor")!;
};

describe("StashEditor 粘贴文件", () => {
  beforeEach(() => {
    invokeMock.mockReset();
    getResourceFileThumbnailMock.mockReset().mockResolvedValue("");
  });

  afterEach(cleanup);

  it("文件条目：读路径分流插 [File #N] 标记，onChange 带文件 sourcePath，粘贴文件名作提示透传", async () => {
    const onChange = vi.fn();
    invokeMock.mockImplementation(async (command: string) =>
      command === "read_clipboard_file_paths" ? ["C:/tmp/产品需求说明.pdf"] : "",
    );
    const editor = renderEditor(onChange);

    firePaste(editor, [fileItem()], "", ["需求说明.pdf"]);

    await waitFor(() => {
      expect(screen.getByText("[File #1]")).toBeTruthy();
    });
    const files = onChange.mock.calls.at(-1)?.[3] as Array<{ sourcePath: string }>;
    expect(files).toHaveLength(1);
    expect(files[0].sourcePath).toBe("C:/tmp/产品需求说明.pdf");
    const pathCall = invokeMock.mock.calls.find(([cmd]) => cmd === "read_clipboard_file_paths");
    expect((pathCall?.[1] as { hintNames?: string[] })?.hintNames).toEqual(["需求说明.pdf"]);
  });

  it("视频扩展名粘贴：走独立视频流插 [Video #N] 标记，onChange 视频参数带 sourcePath", async () => {
    const onChange = vi.fn();
    invokeMock.mockImplementation(async (command: string) =>
      command === "read_clipboard_file_paths" ? ["C:/tmp/成片.mp4"] : "",
    );
    const editor = renderEditor(onChange);

    firePaste(editor, [fileItem()], "", ["成片.mp4"]);

    await waitFor(() => {
      expect(screen.getByText("[Video #1]")).toBeTruthy();
    });
    expect(editor.querySelector(".clipboard-create-file-marker")).toBeNull();
    const videos = onChange.mock.calls.at(-1)?.[2] as Array<{ sourcePath: string }>;
    expect(videos).toHaveLength(1);
    expect(videos[0].sourcePath).toBe("C:/tmp/成片.mp4");
    // 未保存视频的原路径须登记媒体服务授权（库外路径无登记则真机预览 404）。
    expect(authorizeExternalMediaMock).toHaveBeenCalledWith("C:/tmp/成片.mp4");
  });

  it("可解码图片路径：走图片占位流解析缩略图", async () => {
    const onChange = vi.fn();
    getResourceFileThumbnailMock.mockResolvedValue("thumbnail-base64");
    invokeMock.mockImplementation(async (command: string) =>
      command === "read_clipboard_file_paths" ? ["C:/tmp/相册.png"] : "",
    );
    const editor = renderEditor(onChange);

    firePaste(editor, [fileItem()], "");

    const marker = await waitFor(() => {
      const node = editor.querySelector<HTMLElement>(".clipboard-create-image-marker");
      expect(node).toBeTruthy();
      return node!;
    });
    expect(marker.dataset.pending).toBeUndefined();
    const images = onChange.mock.calls.at(-1)?.[1] as Array<{ sourcePath: string; dataUrl: string }>;
    expect(images[0].sourcePath).toBe("C:/tmp/相册.png");
    // 资源缩略图命令恒回 JPEG（2026-12-05 传输编码，透明合成白底）。
    expect(images[0].dataUrl).toBe("data:image/jpeg;base64,thumbnail-base64");
  });

  it("文件条目但路径读不到：退化插文本", async () => {
    const onChange = vi.fn();
    invokeMock.mockImplementation(async (command: string) =>
      command === "read_clipboard_file_paths" ? [] : "",
    );
    const editor = renderEditor(onChange);

    firePaste(editor, [fileItem()], "原始文本");

    await waitFor(() => {
      expect(editor.textContent).toContain("原始文本");
    });
    expect(editor.querySelector(".clipboard-create-file-marker")).toBeNull();
    expect(editor.querySelector(".clipboard-create-image-marker")).toBeNull();
  });

  it("纯文本粘贴：直插文本不触发文件查询", async () => {
    const onChange = vi.fn();
    const editor = renderEditor(onChange);

    firePaste(editor, [], "纯文本内容");

    await waitFor(() => {
      expect(editor.textContent).toContain("纯文本内容");
    });
    expect(invokeMock).not.toHaveBeenCalled();
  });

  it("clipboardData 全空：先试文件路径再落图像 base64 兜底", async () => {
    const onImageError = vi.fn();
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "read_clipboard_file_paths") return [];
      if (command === "read_clipboard_image_base64") throw new Error("no image");
      return "";
    });
    const editor = renderEditor(vi.fn(), onImageError);

    firePaste(editor, [], "");

    await waitFor(() => {
      expect(onImageError).toHaveBeenCalled();
    });
    // 文件查询先于图像兜底执行（Linux 文件粘贴不显于事件的关键路径）。
    expect(invokeMock.mock.calls[0][0]).toBe("read_clipboard_file_paths");
    // 失败占位回滚，无残留标记。
    expect(editor.querySelector(".clipboard-create-image-marker")).toBeNull();
  });

  it("位图项字节为空（0 字节合成文件读出 data:）：回退文件路径拿真缩略", async () => {
    const onImageError = vi.fn();
    // jsdom 空文件 readAsDataURL → "data:;base64,"（拒绝条件命中）→ 图片
    // 直读失败 → 按粘贴文件名走文件路径 → 缩略图 mock 出真缩略。回退链
    // 路跨多个异步步（FileReader → invoke → 缩略命令 → 解析回填），用
    // 真实定时器分段等待。
    invokeMock.mockImplementation(async (command: string) => {
      if (command === "read_clipboard_file_paths") return ["C:/tmp/红点.png"];
      return "";
    });
    getResourceFileThumbnailMock.mockResolvedValue("dGh1bWJuYWls");
    const editor = renderEditor(vi.fn(), onImageError);

    firePaste(
      editor,
      [{
        kind: "file",
        type: "image/png",
        getAsFile: () => new File([], "红点.png", { type: "image/png" }),
      }],
      "",
      ["红点.png"],
    );
    await new Promise((resolve) => setTimeout(resolve, 400));

    const img = editor.querySelector<HTMLImageElement>(
      ".clipboard-create-image-marker .clipboard-create-marker-thumb img",
    )!;
    expect(img).toBeTruthy();
    expect(img.src).toContain("dGh1bWJuYWls");
    expect(editor.querySelector(".clipboard-create-image-marker .clipboard-create-marker-label")?.textContent).toBe(
      "[Image #1]",
    );
    expect(editor.querySelector(".clipboard-create-image-marker")?.getAttribute("data-pending")).toBeNull();
    expect(onImageError).not.toHaveBeenCalled();
  });
});
