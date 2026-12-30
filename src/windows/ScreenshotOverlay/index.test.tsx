// @vitest-environment jsdom
// 截图遮罩交互回归：框选 → 双击任意处直接复制（busy 闸拦下连击）；
// 拖距不足的误触不清旧选区（单击不抹框、双击期间框不丢），拖距足够
// 才替换；标注工具激活后拖拽画笔画、双击复制携带合成图（撤销后退回
// 无标注）；portal 会话（selectable=false）整帧即选区，双击任意处复制
// 整帧；会话收场（screenshot-session-end）复位发生在隐藏期，残留不进
// 待命态。遮罩窗不经 dev mock 命令面，直接 mock Tauri API 与媒体 URL；
// 合成出口 compositeSelectionPng 由 mock 提供（jsdom 无光栅化）。
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import "../../i18n";

const { invokeMock, listenMock } = vi.hoisted(() => ({
  invokeMock: vi.fn(),
  listenMock: vi.fn(),
}));

vi.mock("@tauri-apps/api/core", () => ({
  invoke: invokeMock,
}));

vi.mock("@tauri-apps/api/event", () => ({
  listen: listenMock,
}));

vi.mock("../../domain/mediaUrl", () => ({
  resolveResourceMediaUrl: vi.fn(() => Promise.resolve("blob:mock-frame")),
}));

// 合成出口按测试需要固定为一个合法 dataUrl；单测里用 mockResolvedValueOnce
// 覆盖「合成不可用」的退化路径。
vi.mock("./markupRender", async (importOriginal) => {
  const actual = await importOriginal<typeof import("./markupRender")>();
  return {
    ...actual,
    compositeSelectionPng: vi.fn(() => Promise.resolve("data:image/png;base64,QUFB")),
  };
});

const { default: ScreenshotOverlay } = await import("./index");
const { compositeSelectionPng } = await import("./markupRender");

const FRAME_W = 1024;
const FRAME_H = 768;

/** 事件监听器把手（listenMock 按事件名捕获，模拟 Rust 侧推流/收场）。 */
const handlers = new Map<string, (e: { payload: unknown }) => void>();

function emit(name: string, payload?: unknown) {
  handlers.get(name)?.({ payload });
}

function stubViewport(root: HTMLElement) {
  // jsdom 无布局，clientWidth/Height 恒 0；遮罩按「帧铺满视口」换算图像
  // 坐标，为 0 时 cssToImageRect 拒算。按窗口默认尺寸补上。
  Object.defineProperty(root, "clientWidth", { value: 1024, configurable: true });
  Object.defineProperty(root, "clientHeight", { value: 768, configurable: true });
}

async function startSession(selectable = true) {
  const { container } = render(<ScreenshotOverlay />);
  const root = container.firstElementChild as HTMLElement;
  stubViewport(root);
  await act(async () => {
    emit("screenshot-session", { path: "C:/frames/x.raw", width: FRAME_W, height: FRAME_H, selectable });
    // 帧字节 fetch 链（URL 解析 → fetch → arrayBuffer）全在微任务里。
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();
  });
  return root;
}

/** 拖拽框选 (100,100)-(200,200) 并松开（选区确认，动作条出现）。 */
function dragSelect(root: HTMLElement) {
  fireEvent.mouseDown(root, { button: 0, clientX: 100, clientY: 100 });
  fireEvent.mouseMove(root, { clientX: 200, clientY: 200 });
  fireEvent.mouseUp(root, { clientX: 200, clientY: 200 });
}

function copyCalls() {
  return invokeMock.mock.calls.filter(([cmd]) => cmd === "screenshot_copy_clipboard");
}

beforeEach(() => {
  invokeMock.mockReset();
  listenMock.mockReset();
  handlers.clear();
  // mockReset 而非 mockClear：上游用例可能排队过未被消费的
  // mockResolvedValueOnce（如「撤销后复制」的退化桩），clear 不清 once
  // 队列，会泄漏进后续用例的第一次合成调用；reset 连队列一并清掉并
  // 回到工厂默认实现（返回固定 dataUrl）。
  vi.mocked(compositeSelectionPng).mockReset();
  invokeMock.mockImplementation((cmd: string) => {
    if (cmd === "get_setting") return Promise.resolve("");
    return Promise.resolve({});
  });
  listenMock.mockImplementation((event: string, handler: (e: { payload: unknown }) => void) => {
    handlers.set(event, handler);
    return Promise.resolve(() => {});
  });
  // jsdom 没有 2d 上下文（Not implemented 告警），遮罩只拿它 putImageData，
  // 桩成 null 走组件自身的空闸即可。
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(null);
  vi.stubGlobal(
    "fetch",
    vi.fn(() =>
      Promise.resolve({
        ok: true,
        arrayBuffer: () => Promise.resolve(new Uint8ClampedArray(FRAME_W * FRAME_H * 4).buffer),
      }),
    ),
  );
});

afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("ScreenshotOverlay 双击复制", () => {
  it("框选后双击选区内直接复制，按图像像素选区调命令", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.doubleClick(root, { clientX: 150, clientY: 150 });
    expect(copyCalls()).toHaveLength(1);
    expect(copyCalls()[0]).toEqual([
      "screenshot_copy_clipboard",
      { x: 100, y: 100, width: 100, height: 100 },
    ]);
  });

  it("双击只发一次（busy 闸拦下连击）", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.doubleClick(root, { clientX: 150, clientY: 150 });
    fireEvent.doubleClick(root, { clientX: 150, clientY: 150 });
    expect(copyCalls()).toHaveLength(1);
  });

  it("选区内单击误触（拖距不足）保持选区（动作条还在），不触发动作", async () => {
    const root = await startSession();
    dragSelect(root);
    // 真实单击总带着微小移动：按下（进移动模式）→ 微动 1px → 抬起，
    // 位移不超过阈值不提交，动作条在抬起后恢复。
    fireEvent.mouseDown(root, { button: 0, clientX: 150, clientY: 150 });
    fireEvent.mouseMove(root, { clientX: 151, clientY: 151 });
    expect(root.querySelector(".screenshot-action-bar")).toBeNull(); // 拖拽中暂隐
    fireEvent.mouseUp(root, { clientX: 151, clientY: 151 });
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    expect(copyCalls()).toHaveLength(0);
  });

  it("框内拖拽移动选区：复制坐标随新位置", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.mouseDown(root, { button: 0, clientX: 150, clientY: 150 }); // 框内=移动
    fireEvent.mouseMove(root, { clientX: 250, clientY: 250 });
    fireEvent.mouseUp(root, { clientX: 250, clientY: 250 });
    await act(async () => {
      fireEvent.doubleClick(root, { clientX: 250, clientY: 250 });
    });
    await waitFor(() => expect(copyCalls()).toHaveLength(1));
    expect(copyCalls()[0]).toEqual([
      "screenshot_copy_clipboard",
      { x: 200, y: 200, width: 100, height: 100 },
    ]);
  });

  it("角手柄拖拽缩放选区：复制选区随新尺寸", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.mouseDown(root, { button: 0, clientX: 200, clientY: 200 }); // SE 手柄
    fireEvent.mouseMove(root, { clientX: 300, clientY: 300 });
    fireEvent.mouseUp(root, { clientX: 300, clientY: 300 });
    await act(async () => {
      fireEvent.doubleClick(root, { clientX: 250, clientY: 250 });
    });
    await waitFor(() => expect(copyCalls()).toHaveLength(1));
    expect(copyCalls()[0]).toEqual([
      "screenshot_copy_clipboard",
      { x: 100, y: 100, width: 200, height: 200 },
    ]);
  });

  it("标注工具下快速连笔（双击节奏）不误触发复制收场", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "矩形" }));
    // 第一笔画完，紧接着（500ms 双击窗口内）第二笔起落手（起点避开第
    // 一笔的线，专测连笔节奏而非抓取语义），浏览器合成 dblclick——标注
    // 语义下必须吞掉，不收场、不复制。
    fireEvent.mouseDown(root, { button: 0, clientX: 300, clientY: 300 });
    fireEvent.mouseMove(root, { clientX: 400, clientY: 400 });
    fireEvent.mouseUp(root, { clientX: 400, clientY: 400 });
    fireEvent.mouseDown(root, { button: 0, clientX: 600, clientY: 500 });
    fireEvent.mouseMove(root, { clientX: 500, clientY: 300 });
    fireEvent.mouseUp(root, { clientX: 500, clientY: 300 });
    fireEvent.doubleClick(root, { clientX: 350, clientY: 350 });
    expect(copyCalls()).toHaveLength(0);
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
  });

  it("选中工具下拖动已画笔画改位置，确认时合成图仍在", async () => {
    const root = await startSession();
    dragSelect(root);
    // 画矩形笔画（帧=视口，图像坐标 1:1），位置在选区外。
    fireEvent.click(screen.getByRole("button", { name: "矩形" }));
    fireEvent.mouseDown(root, { button: 0, clientX: 560, clientY: 120 });
    fireEvent.mouseMove(root, { clientX: 660, clientY: 190 });
    fireEvent.mouseUp(root, { clientX: 660, clientY: 190 });
    // 回框选，抓住笔画（范围 560-660×120-190 内）拖 +50,+30。
    fireEvent.click(screen.getByRole("button", { name: "框选" }));
    fireEvent.mouseDown(root, { button: 0, clientX: 580, clientY: 140 });
    fireEvent.mouseMove(root, { clientX: 630, clientY: 170 });
    fireEvent.mouseUp(root, { clientX: 630, clientY: 170 });
    // 拖动不触发复制，动作条健在。
    expect(copyCalls()).toHaveLength(0);
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    // 双击确认：复制照常，笔画（已移动）随合成图上送。
    await act(async () => {
      fireEvent.doubleClick(root, { clientX: 350, clientY: 250 });
    });
    await waitFor(() => expect(copyCalls()).toHaveLength(1));
    expect(String(copyCalls()[0][1].annotated)).toMatch(/^data:image\/png;base64,/);
  });

  it("绘制工具下按住已画形状的线即可拖动改位置（不必切回框选）", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "矩形" }));
    // 画矩形 (300,120)-(420,200)，保持矩形工具不切回框选。
    fireEvent.mouseDown(root, { button: 0, clientX: 300, clientY: 120 });
    fireEvent.mouseMove(root, { clientX: 420, clientY: 200 });
    fireEvent.mouseUp(root, { clientX: 420, clientY: 200 });
    // 按住底边线 (360,200) 拖到 (450,260)：整笔平移 (+90,+60)，不出第二笔。
    fireEvent.mouseDown(root, { button: 0, clientX: 360, clientY: 200 });
    fireEvent.mouseMove(root, { clientX: 450, clientY: 260 });
    fireEvent.mouseUp(root, { clientX: 450, clientY: 260 });
    expect(copyCalls()).toHaveLength(0);
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    // 形状已挪走：旧底边 (360,200) 悬停不再命中（光标回十字）——证明是
    // 移动而非复制；新底边 (450,260)（平移 +90,+60 后）悬停命中（光标 move）。
    fireEvent.mouseMove(root, { clientX: 360, clientY: 200 });
    expect(root.style.cursor).toBe("crosshair");
    fireEvent.mouseMove(root, { clientX: 450, clientY: 260 });
    expect(root.style.cursor).toBe("move");
    // 按内部空白 (450,250)（距大框边线 >pad）仍是画嵌套新形状——抓取
    // 语义不吞绘制手势；大框原位未动（底边悬停仍命中），全程未触发复制。
    fireEvent.mouseDown(root, { button: 0, clientX: 450, clientY: 250 });
    fireEvent.mouseMove(root, { clientX: 500, clientY: 280 });
    fireEvent.mouseUp(root, { clientX: 500, clientY: 280 });
    expect(copyCalls()).toHaveLength(0);
    fireEvent.mouseMove(root, { clientX: 450, clientY: 260 });
    expect(root.style.cursor).toBe("move");
  });

  it("色盘：单按钮弹小色盘，选色收盘生效，Esc/点外先收盘不收场", async () => {
    const root = await startSession();
    dragSelect(root);
    // 点颜色按钮 → 色盘弹出（10 色点）。
    fireEvent.click(screen.getByRole("button", { name: "标注颜色" }));
    expect(document.querySelectorAll(".screenshot-color-dot")).toHaveLength(10);
    // 选绿 → 选色即收盘。
    fireEvent.click(screen.getByRole("button", { name: "标注颜色 #2f9e44" }));
    expect(document.querySelector(".screenshot-palette")).toBeNull();
    // 重开：绿色为当前色（aria-pressed）。
    fireEvent.click(screen.getByRole("button", { name: "标注颜色" }));
    expect(screen.getByRole("button", { name: "标注颜色 #2f9e44" }).getAttribute("aria-pressed")).toBe("true");
    // 点色盘外（遮罩画面上）收盘：手势本身被吞（不开新框选，动作条原位）。
    fireEvent.mouseDown(root, { clientX: 400, clientY: 400 });
    expect(document.querySelector(".screenshot-palette")).toBeNull();
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    // 再开 + Esc：只收盘，会话健在（不是取消收场）；再按 Esc 恢复取消语义。
    fireEvent.click(screen.getByRole("button", { name: "标注颜色" }));
    fireEvent.keyDown(window, { key: "Escape" });
    expect(document.querySelector(".screenshot-palette")).toBeNull();
    expect(root.querySelector("canvas")).not.toBeNull();
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "screenshot_cancel")).toHaveLength(0);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(invokeMock.mock.calls.filter(([cmd]) => cmd === "screenshot_cancel")).toHaveLength(1);
  });

  it("双击选区外同样确定复制（任意位置双击即确定）", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.doubleClick(root, { clientX: 400, clientY: 400 });
    expect(copyCalls()).toHaveLength(1);
    expect(copyCalls()[0]).toEqual([
      "screenshot_copy_clipboard",
      { x: 100, y: 100, width: 100, height: 100 },
    ]);
  });

  it("选区外拖拽误触不清旧选区，拖距足够才替换", async () => {
    const root = await startSession();
    dragSelect(root);
    // 误触（1px 拖距）：旧选区保留、动作条仍在原位。
    fireEvent.mouseDown(root, { button: 0, clientX: 400, clientY: 400 });
    fireEvent.mouseMove(root, { clientX: 401, clientY: 401 });
    fireEvent.mouseUp(root, { clientX: 401, clientY: 401 });
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    expect(copyCalls()).toHaveLength(0);
    // 拖距足够：新框 (300,300)-(500,500) 替换旧选区，动作条随新框重挂。
    fireEvent.mouseDown(root, { button: 0, clientX: 300, clientY: 300 });
    fireEvent.mouseMove(root, { clientX: 500, clientY: 500 });
    fireEvent.mouseUp(root, { clientX: 500, clientY: 500 });
    fireEvent.doubleClick(root, { clientX: 350, clientY: 350 });
    expect(copyCalls()).toHaveLength(1);
    expect(copyCalls()[0]).toEqual([
      "screenshot_copy_clipboard",
      { x: 300, y: 300, width: 200, height: 200 },
    ]);
  });

  it("标注：选矩形工具拖拽画框不清选区，回框选双击确认携带合成图", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "矩形" }));
    // 工具激活后拖拽 = 画标注：不清选区、不触发复制；标注语义下双击
    // 也被抑制（连笔节奏免疫）。
    fireEvent.mouseDown(root, { button: 0, clientX: 300, clientY: 300 });
    fireEvent.mouseMove(root, { clientX: 400, clientY: 400 });
    fireEvent.mouseUp(root, { clientX: 400, clientY: 400 });
    expect(copyCalls()).toHaveLength(0);
    fireEvent.doubleClick(root, { clientX: 350, clientY: 350 });
    expect(copyCalls()).toHaveLength(0);
    // 点回「框选」工具：恢复双击确认语义，带合成图复制。
    fireEvent.click(screen.getByRole("button", { name: "框选" }));
    await act(async () => {
      fireEvent.doubleClick(root, { clientX: 350, clientY: 350 });
    });
    await waitFor(() => expect(copyCalls()).toHaveLength(1));
    const [, args] = copyCalls()[0] as [string, Record<string, unknown>];
    expect(args.x).toBe(100);
    expect(args.annotated).toBe("data:image/png;base64,QUFB");
  });

  it("标注：撤销后复制退回无标注路径", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "矩形" }));
    fireEvent.mouseDown(root, { button: 0, clientX: 300, clientY: 300 });
    fireEvent.mouseMove(root, { clientX: 400, clientY: 400 });
    fireEvent.mouseUp(root, { clientX: 400, clientY: 400 });
    vi.mocked(compositeSelectionPng).mockResolvedValueOnce(null);
    fireEvent.click(screen.getByRole("button", { name: "撤销" }));
    fireEvent.click(screen.getByRole("button", { name: "框选" }));
    await act(async () => {
      fireEvent.doubleClick(root, { clientX: 350, clientY: 350 });
    });
    await waitFor(() => expect(copyCalls()).toHaveLength(1));
    // 笔画栈已空：合成出口不应被调（更不消费上方的退化桩）。
    expect(compositeSelectionPng).not.toHaveBeenCalled();
    const [, args] = copyCalls()[0] as [string, Record<string, unknown>];
    expect(args.annotated).toBeUndefined();
  });

  it("标注：Ctrl+Z 键盘撤销同效", async () => {
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "矩形" }));
    fireEvent.mouseDown(root, { button: 0, clientX: 300, clientY: 300 });
    fireEvent.mouseMove(root, { clientX: 400, clientY: 400 });
    fireEvent.mouseUp(root, { clientX: 400, clientY: 400 });
    fireEvent.keyDown(window, { key: "z", ctrlKey: true });
    fireEvent.click(screen.getByRole("button", { name: "框选" }));
    await act(async () => {
      fireEvent.doubleClick(root, { clientX: 350, clientY: 350 });
    });
    await waitFor(() => expect(copyCalls()).toHaveLength(1));
    expect(compositeSelectionPng).not.toHaveBeenCalled();
    const [, args] = copyCalls()[0] as [string, Record<string, unknown>];
    expect(args.annotated).toBeUndefined();
  });

  it("portal 会话（整帧即选区）双击任意处复制整帧", async () => {
    const root = await startSession(false);
    fireEvent.doubleClick(root, { clientX: 500, clientY: 400 });
    expect(copyCalls()).toEqual([
      ["screenshot_copy_clipboard", { x: 0, y: 0, width: 1024, height: 768 }],
    ]);
  });

  it("会话收场复位发生在隐藏期：上一会话残留不进待命态、新会话干净起步", async () => {
    const root = await startSession();
    dragSelect(root);
    expect(root.querySelector("canvas")).not.toBeNull();
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    expect(root.querySelector(".screenshot-spotlight")).not.toBeNull();
    await act(async () => {
      emit("screenshot-session-end");
      await Promise.resolve();
    });
    // 回纯黑幕待命态：canvas 卸载，选区/聚光灯/动作条全部消失。
    expect(root.querySelector("canvas")).toBeNull();
    expect(root.querySelector(".screenshot-action-bar")).toBeNull();
    expect(root.querySelector(".screenshot-spotlight")).toBeNull();
    // 下一次会话从干净态起步：旧选区不复活、帧重新加载。
    await act(async () => {
      emit("screenshot-session", {
        path: "C:/frames/y.raw",
        width: FRAME_W,
        height: FRAME_H,
        selectable: true,
      });
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    expect(root.querySelector("canvas")).not.toBeNull();
    expect(root.querySelector(".screenshot-action-bar")).toBeNull();
    expect(copyCalls()).toHaveLength(0);
  });
});

describe("ScreenshotOverlay 翻译", () => {
  const PAYLOAD = {
    width: 100,
    height: 100,
    lang: "en",
    sameLang: false,
    blocks: [{ x: 10, y: 10, width: 80, height: 20, source: "Hello", translated: "你好" }],
  };

  function translateCalls() {
    return invokeMock.mock.calls.filter(([cmd]) => cmd === "screenshot_translate");
  }

  it("动作条翻译按钮按选区与界面语言调命令，成功后盖图层挂载", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_setting") return Promise.resolve("");
      if (cmd === "screenshot_translate") return Promise.resolve(PAYLOAD);
      return Promise.resolve({});
    });
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "翻译" }));
    await waitFor(() => expect(root.querySelector(".screenshot-translate-layer")).not.toBeNull());
    expect(translateCalls()[0]).toEqual([
      "screenshot_translate",
      { x: 100, y: 100, width: 100, height: 100, to: "zh-CN" },
    ]);
  });

  it("数字键 5 同效，带标注翻译携带合成图", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_setting") return Promise.resolve("");
      if (cmd === "screenshot_translate") return Promise.resolve(PAYLOAD);
      return Promise.resolve({});
    });
    const root = await startSession();
    dragSelect(root);
    // 画一笔矩形标注（选区外，同既有标注用例的画法）再翻译：
    // annotated 合成图必须随命令上送。
    fireEvent.click(screen.getByRole("button", { name: "矩形" }));
    fireEvent.mouseDown(root, { button: 0, clientX: 300, clientY: 300 });
    fireEvent.mouseMove(root, { clientX: 400, clientY: 400 });
    fireEvent.mouseUp(root, { clientX: 400, clientY: 400 });
    fireEvent.keyDown(window, { key: "5" });
    await waitFor(() => expect(translateCalls()).toHaveLength(1));
    const args = translateCalls()[0][1] as Record<string, unknown>;
    expect(args.annotated).toBe("data:image/png;base64,QUFB");
    expect(args.to).toBe("zh-CN");
    await waitFor(() => expect(root.querySelector(".screenshot-translate-layer")).not.toBeNull());
  });

  it("Esc 先收盖图层不收场（screenshot_cancel 未调），再按才是取消", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_setting") return Promise.resolve("");
      if (cmd === "screenshot_translate") return Promise.resolve(PAYLOAD);
      return Promise.resolve({});
    });
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "翻译" }));
    await waitFor(() => expect(root.querySelector(".screenshot-translate-layer")).not.toBeNull());
    fireEvent.keyDown(window, { key: "Escape" });
    expect(root.querySelector(".screenshot-translate-layer")).toBeNull();
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "screenshot_cancel")).toBe(false);
    fireEvent.keyDown(window, { key: "Escape" });
    expect(invokeMock.mock.calls.some(([cmd]) => cmd === "screenshot_cancel")).toBe(true);
  });

  it("重新框选清盖图层", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_setting") return Promise.resolve("");
      if (cmd === "screenshot_translate") return Promise.resolve(PAYLOAD);
      return Promise.resolve({});
    });
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "翻译" }));
    await waitFor(() => expect(root.querySelector(".screenshot-translate-layer")).not.toBeNull());
    dragSelect(root);
    expect(root.querySelector(".screenshot-translate-layer")).toBeNull();
  });

  it("复制按钮带合成 dataURL 调 screenshot_copy_png_dataurl，成功回显已复制", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_setting") return Promise.resolve("");
      if (cmd === "screenshot_translate") return Promise.resolve(PAYLOAD);
      return Promise.resolve({});
    });
    vi.spyOn(HTMLCanvasElement.prototype, "toDataURL").mockReturnValue("data:image/png;base64,QUVB");
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "翻译" }));
    await waitFor(() => expect(root.querySelector(".screenshot-translate-layer")).not.toBeNull());
    fireEvent.click(screen.getByRole("button", { name: "复制译文图" }));
    await waitFor(() => {
      expect(invokeMock.mock.calls.some(([cmd, args]) =>
        cmd === "screenshot_copy_png_dataurl" && (args as { dataUrl?: string }).dataUrl === "data:image/png;base64,QUVB",
      )).toBe(true);
    });
    expect(screen.getByRole("button", { name: "复制译文图" }).textContent).toBe("已复制");
  });

  it("空结果与已是目标语言走提示条不挂层", async () => {
    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_setting") return Promise.resolve("");
      if (cmd === "screenshot_translate") {
        return Promise.resolve({ ...PAYLOAD, blocks: [], sameLang: false });
      }
      return Promise.resolve({});
    });
    const root = await startSession();
    dragSelect(root);
    fireEvent.click(screen.getByRole("button", { name: "翻译" }));
    await waitFor(() => expect(screen.getByText("未识别到文字")).not.toBeNull());
    expect(root.querySelector(".screenshot-translate-layer")).toBeNull();

    invokeMock.mockImplementation((cmd: string) => {
      if (cmd === "get_setting") return Promise.resolve("");
      if (cmd === "screenshot_translate") {
        return Promise.resolve({ ...PAYLOAD, sameLang: true });
      }
      return Promise.resolve({});
    });
    fireEvent.click(screen.getByRole("button", { name: "翻译" }));
    await waitFor(() => expect(screen.getByText("原文已是目标语言，无需翻译")).not.toBeNull());
    expect(root.querySelector(".screenshot-translate-layer")).toBeNull();
  });
});

describe("ScreenshotOverlay 首帧就绪握手", () => {
  it("帧字节上屏后带后端会话序号回执 screenshot_overlay_ready（画好才亮），十字线初始即落在光标处", async () => {
    const { container } = render(<ScreenshotOverlay />);
    const root = container.firstElementChild as HTMLElement;
    stubViewport(root);
    await act(async () => {
      emit("screenshot-session", {
        path: "C:/frames/x.raw",
        width: FRAME_W,
        height: FRAME_H,
        selectable: true,
        seq: 41,
        cursorX: 320,
        cursorY: 240,
      });
      // 帧字节 fetch 链（URL 解析 → fetch → arrayBuffer）全在微任务里。
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
      await Promise.resolve();
    });
    const readyCalls = invokeMock.mock.calls.filter(([cmd]) => cmd === "screenshot_overlay_ready");
    expect(readyCalls).toHaveLength(1);
    expect(readyCalls[0]).toEqual(["screenshot_overlay_ready", { seq: 41 }]);
    // 十字线初始位置：亮窗即出（无需任何鼠标移动事件）。
    const h = root.querySelector<HTMLElement>(".screenshot-crosshair-h");
    const v = root.querySelector<HTMLElement>(".screenshot-crosshair-v");
    expect(h?.style.top).toBe("240px");
    expect(v?.style.left).toBe("320px");
    // 会话收场复位不回执（无帧无回执）。
    await act(async () => {
      emit("screenshot-session-end");
      await Promise.resolve();
    });
    const after = invokeMock.mock.calls.filter(([cmd]) => cmd === "screenshot_overlay_ready");
    expect(after).toHaveLength(1);
  });
});

describe("ScreenshotOverlay 确认期间无闪烁", () => {
  it("双击全程（按下-抬起×2，无位移）动作条纹丝不动，不闪隐", async () => {
    const root = await startSession();
    dragSelect(root);
    // 双击 = 两次按下-抬起，全程无位移：按下即置 0×0 预览会让动作条
    // 闪隐再闪回（确认时「闪烁」的来源之一），预览必须由真实移动落位。
    fireEvent.mouseDown(root, { button: 0, clientX: 150, clientY: 150 });
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    fireEvent.mouseUp(root, { clientX: 150, clientY: 150 });
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    fireEvent.mouseDown(root, { button: 0, clientX: 150, clientY: 150 });
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    fireEvent.mouseUp(root, { clientX: 150, clientY: 150 });
    expect(root.querySelector(".screenshot-action-bar")).not.toBeNull();
    // 双击语义不受影响：确认复制仍触发。
    fireEvent.doubleClick(root, { clientX: 150, clientY: 150 });
    expect(copyCalls()).toHaveLength(1);
  });
});
