import { expect, test, type Page } from "@playwright/test";

// 截图遮罩真浏览器交互回归（dev mock 上跑）。遮罩窗是独立 webview
// （/?screenshot=1），这里用真鼠标事件拖拽 + 像素读回断言，复现并锁死
// jsdom 合成事件测不出的方向类交互。帧文件在浏览器 mock 里不存在（帧
// 画布不上屏），不影响标注画布（markup canvas）的像素断言。
//
// 断言坐标口径：会话帧尺寸 = 视口尺寸 → CSS↔图像系数 1:1，像素直读；
// 非 1:1 帧（dpr≠1 模拟）单独一组，像素断言一律 ×ratio 换算。
//
// 「用户旅程」一组走完整操作流，并在页面 boot 后包一层 invoke 记录器，
// 直接断言动作命令的参数（比看界面回显更接近真相）。

const OVERLAY_URL = "/?screenshot=1";

type MockWindow = Window & {
  __TAURI_MOCK_EMIT__?: (event: string, payload: unknown) => void;
  __FRAME__?: { w: number; h: number };
  __INVOKE_LOG__?: Array<{ cmd: string; args: Record<string, unknown> }>;
};

/** 起一个可选的会话：帧尺寸 = 视口尺寸 × ratio（ratio=1.25 模拟 dpr≠1
 *  的物理/CSS 双口径）。浏览器 mock 里帧文件不存在（media URL 404），
 *  先桩掉 fetch 返回足额字节让帧上屏、黑幕撤掉，交互才可达。 */
async function startSession(page: Page, ratio = 1): Promise<void> {
  await page.addInitScript(() => {
    // 帧字节桩：遮罩校验字节数（w*h*4）必须精确，尺寸从会话发射前挂的
    // __FRAME__ 读取。
    const mockWindow = window as unknown as MockWindow;
    window.fetch = (async () => {
      const frame = mockWindow.__FRAME__ ?? { w: window.innerWidth, h: window.innerHeight };
      return {
        ok: true,
        arrayBuffer: async () => new ArrayBuffer(frame.w * frame.h * 4),
      } as unknown as Response;
    }) as typeof window.fetch;
  });
  await page.goto(OVERLAY_URL);
  // 遮罩的 listen 是异步注册：发射早于注册事件就丢了。轮询重发直到
  // 画布出现（与真实应用「窗口先建好、事件后到」的时序对齐）。
  await expect(async () => {
    await page.evaluate((ratio) => {
      const mockWindow = window as unknown as MockWindow;
      const w = Math.round(window.innerWidth * ratio);
      const h = Math.round(window.innerHeight * ratio);
      mockWindow.__FRAME__ = { w, h };
      mockWindow.__TAURI_MOCK_EMIT__!("screenshot-session", {
        path: "C:/mock/frame.rgba",
        width: w,
        height: h,
        selectable: true,
      });
    }, ratio);
    await expect(page.locator(".screenshot-overlay canvas").first()).toBeVisible();
  }).toPass({ timeout: 10_000 });
}

/** 帧桩 + invoke 记录器 + 会话起播一条龙（用户旅程组用）。 */
async function bootSessionWithLog(page: Page): Promise<void> {
  await page.addInitScript(() => {
    const mockWindow = window as unknown as MockWindow;
    window.fetch = (async () => {
      const frame = mockWindow.__FRAME__ ?? { w: window.innerWidth, h: window.innerHeight };
      return {
        ok: true,
        arrayBuffer: async () => new ArrayBuffer(frame.w * frame.h * 4),
      } as unknown as Response;
    }) as typeof window.fetch;
  });
  await page.goto(OVERLAY_URL);
  // mock 动态 import 装好之后再包 invoke 记录器。
  await page.waitForFunction(() => "__TAURI_INTERNALS__" in window, undefined, { timeout: 10_000 });
  await page.evaluate(() => {
    const internals = (
      window as unknown as {
        __TAURI_INTERNALS__: { invoke: (cmd: string, args?: Record<string, unknown>) => Promise<unknown> };
      }
    ).__TAURI_INTERNALS__;
    const orig = internals.invoke.bind(internals);
    const mockWindow = window as unknown as MockWindow;
    mockWindow.__INVOKE_LOG__ = [];
    internals.invoke = (cmd: string, args?: Record<string, unknown>) => {
      mockWindow.__INVOKE_LOG__!.push({ cmd, args: args ?? {} });
      return orig(cmd, args);
    };
  });
  await expect(async () => {
    await page.evaluate(() => {
      const mockWindow = window as unknown as MockWindow;
      mockWindow.__FRAME__ = { w: window.innerWidth, h: window.innerHeight };
      mockWindow.__TAURI_MOCK_EMIT__!("screenshot-session", {
        path: "C:/mock/frame.rgba",
        width: window.innerWidth,
        height: window.innerHeight,
        selectable: true,
      });
    });
    await expect(page.locator(".screenshot-overlay canvas").first()).toBeVisible();
  }).toPass({ timeout: 10_000 });
}

/** 读某命令的全部调用参数。 */
async function invocations(page: Page, cmd: string): Promise<Array<Record<string, unknown>>> {
  return page.evaluate((cmd) => {
    const mockWindow = window as unknown as MockWindow;
    return (mockWindow.__INVOKE_LOG__ ?? []).filter((entry) => entry.cmd === cmd).map((entry) => entry.args);
  }, cmd);
}

/** 真鼠标拖拽（步进移动，贴近真实事件序列）。 */
async function drag(page: Page, x0: number, y0: number, x1: number, y1: number): Promise<void> {
  await page.mouse.move(x0, y0);
  await page.mouse.down();
  await page.mouse.move(x1, y1, { steps: 10 });
  await page.mouse.up();
}

/** 标注画布某点的 alpha（0 = 无笔画覆盖）。 */
async function pixelAlpha(page: Page, x: number, y: number): Promise<number> {
  return page.evaluate(([px, py]) => {
    const canvas = document.querySelector(".screenshot-markup") as HTMLCanvasElement;
    const ctx = canvas.getContext("2d")!;
    return ctx.getImageData(px, py, 1, 1).data[3];
  }, [x, y]);
}

/** 标注画布全部非透明像素数。 */
async function markupPixelCount(page: Page): Promise<number> {
  return page.evaluate(() => {
    const canvas = document.querySelector(".screenshot-markup") as HTMLCanvasElement;
    const ctx = canvas.getContext("2d")!;
    const d = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
    let count = 0;
    for (let i = 3; i < d.length; i += 4) if (d[i] > 0) count++;
    return count;
  });
}

/** 框选选区（默认工具即「框选」，直接拖），选区确认后动作条出现。 */
async function selectRegion(page: Page): Promise<void> {
  await drag(page, 200, 150, 500, 350);
  await expect(page.locator(".screenshot-action-bar")).toBeVisible();
}

test.describe("截图遮罩交互", () => {
  test("框选：四个对角方向拖出的选区一致（反向拖拽同效）", async ({ page }) => {
    await startSession(page);
    // 正向：左上→右下
    await drag(page, 200, 150, 500, 350);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
    // 反向：右下→左上（重新框选，位置尺寸相同）
    await drag(page, 500, 350, 200, 150);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
    // 另两个对角：左下→右上、右上→左下
    await drag(page, 200, 350, 500, 150);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
    await drag(page, 500, 150, 200, 350);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
  });

  test("矩形标注：四方向拖拽均成形（边界中点像素读回）", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "矩形" }).click();
    // 每方向画一个 80×60 的小框；四框互不相连且起笔点避开前一笔的边线
    // 带（抓取语义下压线起笔=拖动上一笔），框边中点必有色。
    const cases = [
      { x0: 550, y0: 100, x1: 630, y1: 160 }, // 右下（正方向）
      { x0: 700, y0: 260, x1: 620, y1: 200 }, // 左上（反向）
      { x0: 550, y0: 420, x1: 630, y1: 480 }, // 右下（避开动作条下方起笔）
      { x0: 700, y0: 480, x1: 780, y1: 420 }, // 右上（反向）
    ];
    for (const c of cases) {
      await drag(page, c.x0, c.y0, c.x1, c.y1);
      const midX = Math.round((c.x0 + c.x1) / 2);
      const midY = Math.round((c.y0 + c.y1) / 2);
      const top = await pixelAlpha(page, midX, Math.min(c.y0, c.y1));
      const bottom = await pixelAlpha(page, midX, Math.max(c.y0, c.y1));
      const left = await pixelAlpha(page, Math.min(c.x0, c.x1), midY);
      const right = await pixelAlpha(page, Math.max(c.x0, c.x1), midY);
      expect(Math.max(top, bottom, left, right), `方向 (${c.x0},${c.y0})->(${c.x1},${c.y1}) 须成形`).toBeGreaterThan(0);
    }
  });

  test("椭圆标注：四方向拖拽均成形", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "椭圆" }).click();
    const cases = [
      { x0: 550, y0: 100, x1: 630, y1: 160 },
      { x0: 630, y0: 160, x1: 550, y1: 100 },
      { x0: 550, y0: 300, x1: 630, y1: 360 },
      { x0: 550, y0: 360, x1: 630, y1: 300 },
    ];
    for (const c of cases) {
      await drag(page, c.x0, c.y0, c.x1, c.y1);
      const midX = Math.round((c.x0 + c.x1) / 2);
      const midY = Math.round((c.y0 + c.y1) / 2);
      const top = await pixelAlpha(page, midX, Math.min(c.y0, c.y1));
      const bottom = await pixelAlpha(page, midX, Math.max(c.y0, c.y1));
      const left = await pixelAlpha(page, Math.min(c.x0, c.x1), midY);
      const right = await pixelAlpha(page, Math.max(c.x0, c.x1), midY);
      expect(Math.max(top, bottom, left, right), `方向 (${c.x0},${c.y0})->(${c.x1},${c.y1}) 须成形`).toBeGreaterThan(0);
    }
  });

  test("箭头标注：四方向拖拽均成形（线身中点像素读回）", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "箭头" }).click();
    // 四箭头四个方向、互不相连（起笔点避开前一笔线身 ±pad）。
    const cases = [
      { x0: 550, y0: 100, x1: 640, y1: 170 }, // 右下
      { x0: 640, y0: 270, x1: 550, y1: 200 }, // 左上（反向）
      { x0: 550, y0: 420, x1: 640, y1: 350 }, // 右上
      { x0: 640, y0: 500, x1: 550, y1: 570 }, // 左下（反向）
    ];
    for (const c of cases) {
      await drag(page, c.x0, c.y0, c.x1, c.y1);
      const midX = Math.round((c.x0 + c.x1) / 2);
      const midY = Math.round((c.y0 + c.y1) / 2);
      const alpha = await pixelAlpha(page, midX, midY);
      expect(alpha, `方向 (${c.x0},${c.y0})->(${c.x1},${c.y1}) 线身中点须有色`).toBeGreaterThan(0);
    }
  });

  test("画笔标注：任意方向笔迹成形", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "画笔" }).click();
    // 反向（右上→左下）拖一笔，路径中点读回。
    await drag(page, 700, 150, 600, 250);
    expect(await pixelAlpha(page, 650, 200)).toBeGreaterThan(0);
    // 正向再来一笔。
    await drag(page, 620, 300, 720, 400);
    expect(await pixelAlpha(page, 670, 350)).toBeGreaterThan(0);
  });

  test("标注工具下快速连笔（双击节奏）不触发复制收场", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "矩形" }).click();
    // 两笔背靠背（第二笔落在 500ms 双击窗口内）：标注语义吞掉 dblclick，
    // 不收场、不报错（mock 下复制会以 error 呈现，无 error 即未触发）。
    await drag(page, 550, 100, 640, 170);
    await drag(page, 640, 170, 550, 100);
    await expect(page.locator(".screenshot-error")).toHaveCount(0);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
  });

  test("框内拖拽移动选区；SE 角手柄缩放；框选工具双击确认", async ({ page }) => {
    await startSession(page);
    await drag(page, 200, 150, 500, 350);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
    const spotlight = page.locator(".screenshot-spotlight");
    // 框内按下拖拽 = 移动：+100,+50。
    await drag(page, 350, 250, 450, 300);
    const moved = await spotlight.boundingBox();
    expect(moved?.x).toBeCloseTo(300, 0);
    expect(moved?.y).toBeCloseTo(200, 0);
    // SE 角手柄（RESIZE_HANDLES[4]）往外拖 = 放大：手柄 boundingBox 左上
    // 角 +80/+60（命中点即中心 −5），新右下角 = (600+75, 400+55)。
    const handle = page.locator(".screenshot-handle").nth(4);
    const hb = await handle.boundingBox();
    await page.mouse.move(hb!.x + 5, hb!.y + 5);
    await page.mouse.down();
    await page.mouse.move(hb!.x + 80, hb!.y + 60, { steps: 6 });
    await page.mouse.up();
    const grown = await spotlight.boundingBox();
    expect(grown?.width).toBeCloseTo(375, 0);
    expect(grown?.height).toBeCloseTo(255, 0);
    // 点回「框选」工具：双击确认语义恢复，复制触发（mock 无会话 → 以
    // error 呈现，error 出现即复制确实被调起）。
    await page.getByRole("button", { name: "框选" }).click();
    await page.mouse.dblclick(400, 300);
    await expect(page.locator(".screenshot-error")).toBeVisible();
  });

  test("非 1:1 帧（dpr≠1 模拟）：反向拖拽标注仍成形", async ({ page }) => {
    // 帧物理像素 = 视口 CSS × 1.25（2560x1440 屏 125% 缩放的口径）。
    await startSession(page, 1.25);
    await selectRegion(page);
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 630, 160, 550, 100); // 反向
    // 像素断言只能读画布 backing（图像像素）：CSS 点 ×1.25 换算后取顶
    // 边中点 ±4 采样（线宽 4 图像像素）。CSS 直读在 ratio≠1 下不成立。
    const best = await page.evaluate(() => {
      const canvas = document.querySelector(".screenshot-markup") as HTMLCanvasElement;
      const ctx = canvas.getContext("2d")!;
      let best = 0;
      for (let dx = -4; dx <= 4; dx++) {
        for (let dy = -4; dy <= 4; dy++) {
          best = Math.max(
            best,
            ctx.getImageData(Math.round(590 * 1.25) + dx, Math.round(100 * 1.25) + dy, 1, 1).data[3],
          );
        }
      }
      return best;
    });
    expect(best, "反向框的顶边中点（图像像素口径）须有色").toBeGreaterThan(0);
  });
});

test.describe("截图遮罩用户旅程", () => {
  test("全链路：框选→四种标注→回框选双击→复制命令携带合成图与正确选区", async ({ page }) => {
    await bootSessionWithLog(page);
    // 框选 (200,150)-(500,350)，四种标注各一笔，回框选双击确认。
    await drag(page, 200, 150, 500, 350);
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 560, 120, 660, 190);
    await page.getByRole("button", { name: "椭圆" }).click();
    await drag(page, 560, 240, 660, 300);
    await page.getByRole("button", { name: "箭头" }).click();
    await drag(page, 240, 420, 330, 470);
    await page.getByRole("button", { name: "画笔" }).click();
    await drag(page, 380, 400, 470, 460);
    await page.getByRole("button", { name: "框选" }).click();
    await page.mouse.dblclick(430, 130);
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(1);
    const [args] = await invocations(page, "screenshot_copy_clipboard");
    expect(args.x).toBe(200);
    expect(args.y).toBe(150);
    expect(args.width).toBe(300);
    expect(args.height).toBe(200);
    expect(String(args.annotated)).toMatch(/^data:image\/png;base64,/);
    // mock 无会话命令面：复制会以 error 呈现——顺带证明命令确实被调起。
    await expect(page.locator(".screenshot-error")).toBeVisible();
  });

  test("8 向手柄矩阵：角拖两轴、边拖单轴，方向与幅度正确", async ({ page }) => {
    await startSession(page);
    await drag(page, 200, 150, 500, 350);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
    const spotlight = page.locator(".screenshot-spotlight");
    // RESIZE_HANDLES 顺序 [nw,n,ne,e,se,s,sw,w]，各拖 (dx,dy)。
    const cases = [
      { i: 0, dx: -30, dy: -30, dw: 30, dh: 30 }, // nw 外拖两轴
      { i: 1, dx: 0, dy: -25, dw: 0, dh: 25 }, // n 上拖单轴
      { i: 2, dx: 30, dy: -20, dw: 30, dh: 20 }, // ne
      { i: 3, dx: 35, dy: 0, dw: 35, dh: 0 }, // e 右拖单轴
      { i: 4, dx: 40, dy: 30, dw: 40, dh: 30 }, // se
      { i: 5, dx: 0, dy: 30, dw: 0, dh: 30 }, // s 下拖单轴
      { i: 6, dx: -25, dy: 25, dw: 25, dh: 25 }, // sw
      { i: 7, dx: -30, dy: 0, dw: 30, dh: 0 }, // w 左拖单轴
    ];
    for (const item of cases) {
      const before = await spotlight.boundingBox();
      const handle = page.locator(".screenshot-handle").nth(item.i);
      const hb = await handle.boundingBox();
      await page.mouse.move(hb!.x + 5, hb!.y + 5);
      await page.mouse.down();
      await page.mouse.move(hb!.x + 5 + item.dx, hb!.y + 5 + item.dy, { steps: 6 });
      await page.mouse.up();
      const after = await spotlight.boundingBox();
      expect(after!.width - before!.width, `手柄 ${item.i} 宽度变化`).toBeCloseTo(item.dw, 0);
      expect(after!.height - before!.height, `手柄 ${item.i} 高度变化`).toBeCloseTo(item.dh, 0);
    }
  });

  test("nw 手柄往内拖过头：最小尺寸 6px 且锚边（右下）固定", async ({ page }) => {
    await startSession(page);
    await drag(page, 200, 150, 500, 350);
    const spotlight = page.locator(".screenshot-spotlight");
    const handle = page.locator(".screenshot-handle").nth(0);
    await handle.waitFor();
    const hb = await handle.boundingBox();
    await page.mouse.move(hb!.x + 5, hb!.y + 5);
    await page.mouse.down();
    await page.mouse.move(498, 348, { steps: 8 }); // 拖过锚边内侧
    await page.mouse.up();
    const box = await spotlight.boundingBox();
    expect(box!.width).toBeCloseTo(6, 0);
    expect(box!.height).toBeCloseTo(6, 0);
    expect(box!.x).toBeCloseTo(494, 0); // 右下锚边 (500,350) 固定
    expect(box!.y).toBeCloseTo(344, 0);
  });

  test("整框移动到视口右下角外：钳在视口内", async ({ page }) => {
    await startSession(page);
    await drag(page, 200, 150, 400, 300);
    const spotlight = page.locator(".screenshot-spotlight");
    await drag(page, 300, 220, 1200, 700); // 指针到视口内右下角
    const box = await spotlight.boundingBox();
    const viewport = page.viewportSize()!;
    expect(box!.x + box!.width).toBeCloseTo(viewport.width, 0);
    expect(box!.y + box!.height).toBeCloseTo(viewport.height, 0);
  });

  test("双击语义矩阵：标注工具/手柄上不确认，按钮双击恰一次", async ({ page }) => {
    await bootSessionWithLog(page);
    await drag(page, 200, 150, 500, 350);
    // 标注工具双击：不确认。
    await page.getByRole("button", { name: "矩形" }).click();
    await page.mouse.dblclick(350, 250);
    expect(await invocations(page, "screenshot_copy_clipboard")).toHaveLength(0);
    // 手柄上快速两击：不确认。
    const hb = await page.locator(".screenshot-handle").nth(4).boundingBox();
    await page.mouse.dblclick(hb!.x + 5, hb!.y + 5);
    expect(await invocations(page, "screenshot_copy_clipboard")).toHaveLength(0);
    // 回框选：双击确认恰一次。
    await page.getByRole("button", { name: "框选" }).click();
    await page.mouse.dblclick(400, 300);
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(1);
    // 动作条复制按钮双击：两次 click 各触发一次（mock 即时拒绝立刻重开
    // busy 闸；真实后端成功即隐藏窗口，第二次 click 落在空场），dblclick
    // 本身被动作条守卫拦下、不引入第三次。
    await page.getByRole("button", { name: "复制" }).dblclick();
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(3);
  });

  test("键盘全键位：Enter 默认动作、数字键直达、Esc 取消、Ctrl+Z 撤销", async ({ page }) => {
    await bootSessionWithLog(page);
    await drag(page, 200, 150, 500, 350);
    // Enter = 默认动作（入库）。
    await page.keyboard.press("Enter");
    await expect
      .poll(async () => (await invocations(page, "screenshot_save_to_library")).length, { timeout: 5000 })
      .toBe(1);
    expect((await invocations(page, "screenshot_save_to_library"))[0].width).toBe(300);
    // 数字 2 = 复制。
    await page.keyboard.press("2");
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(1);
    // 数字 4 = 识图。
    await page.keyboard.press("4");
    await expect
      .poll(async () => (await invocations(page, "screenshot_ocr")).length, { timeout: 5000 })
      .toBe(1);
    // Esc = 取消命令。
    await page.keyboard.press("Escape");
    await expect
      .poll(async () => (await invocations(page, "screenshot_cancel")).length, { timeout: 5000 })
      .toBe(1);
    // Ctrl+Z / Ctrl+Shift+Z：画两笔 → 撤销 → 重做 → 复制带合成图。
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 560, 120, 660, 190);
    await drag(page, 560, 240, 660, 300);
    await page.keyboard.press("Control+z");
    await page.keyboard.press("Shift+Control+z");
    await page.getByRole("button", { name: "框选" }).click();
    await page.mouse.dblclick(350, 250);
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(2);
    const [last] = (await invocations(page, "screenshot_copy_clipboard")).slice(-1);
    expect(String(last.annotated)).toMatch(/^data:image\/png;base64,/);
  });

  test("误触矩阵：框内/框外/手柄单击、2px 微拖——选区与命令面全静默", async ({ page }) => {
    await bootSessionWithLog(page);
    await drag(page, 200, 150, 500, 350);
    const spotlight = page.locator(".screenshot-spotlight");
    const before = await spotlight.boundingBox();
    // 框内单击。
    await page.mouse.move(350, 250);
    await page.mouse.down();
    await page.mouse.up();
    // 框外单击。
    await page.mouse.move(700, 500);
    await page.mouse.down();
    await page.mouse.up();
    // 手柄单击（SE）。
    const hb = await page.locator(".screenshot-handle").nth(4).boundingBox();
    await page.mouse.move(hb!.x + 5, hb!.y + 5);
    await page.mouse.down();
    await page.mouse.up();
    // 框内 2px 微拖：移动语义按 1px 阈值生效（位移 2px），框不被替换、
    // 尺寸不变、无任何命令触发。
    await drag(page, 350, 250, 352, 252);
    const after = await spotlight.boundingBox();
    expect(after!.x).toBeCloseTo(before!.x! + 2, 0);
    expect(after!.y).toBeCloseTo(before!.y! + 2, 0);
    expect(after!.width).toBeCloseTo(before!.width, 0);
    expect(after!.height).toBeCloseTo(before!.height, 0);
    expect(await invocations(page, "screenshot_copy_clipboard")).toHaveLength(0);
    expect(await invocations(page, "screenshot_cancel")).toHaveLength(0);
  });

  test("移动选区后画标注：合成图与复制坐标随新选区", async ({ page }) => {
    await bootSessionWithLog(page);
    await drag(page, 200, 150, 500, 350);
    await drag(page, 350, 250, 450, 300); // 移动 +100,+50 → (300,200,300,200)
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 320, 220, 420, 280); // 在新框内画一笔
    await page.getByRole("button", { name: "框选" }).click();
    await page.mouse.dblclick(400, 300);
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(1);
    const [args] = await invocations(page, "screenshot_copy_clipboard");
    expect(args.x).toBe(300);
    expect(args.y).toBe(200);
    expect(String(args.annotated)).toMatch(/^data:image\/png;base64,/);
  });

  test("会话收场复位：重新唤起后标注不复活，新会话可正常工作", async ({ page }) => {
    await startSession(page);
    await drag(page, 200, 150, 500, 350);
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 560, 120, 660, 190);
    expect(await markupPixelCount(page)).toBeGreaterThan(0);
    // 模拟 Rust 收场（end）→ 再次唤起（新 session）。
    await page.evaluate(() => {
      const mockWindow = window as unknown as MockWindow;
      mockWindow.__TAURI_MOCK_EMIT__!("screenshot-session-end", null);
      mockWindow.__TAURI_MOCK_EMIT__!("screenshot-session", {
        path: "C:/mock/frame2.rgba",
        width: window.innerWidth,
        height: window.innerHeight,
        selectable: true,
      });
    });
    await page.waitForTimeout(400);
    // 待命干净：无动作条、无笔画（旧标注不复活）。
    expect(await page.locator(".screenshot-action-bar").count()).toBe(0);
    expect(await markupPixelCount(page)).toBe(0);
    // 新会话可正常框选工作。
    await drag(page, 200, 150, 500, 350);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
  });

  test("portal 会话（整帧）：标注可画，双击语义随工具，复制整帧", async ({ page }) => {
    await bootSessionWithLog(page);
    // 重新起一个 selectable=false 的会话。
    await page.evaluate(() => {
      const mockWindow = window as unknown as MockWindow;
      mockWindow.__TAURI_MOCK_EMIT__!("screenshot-session-end", null);
      mockWindow.__TAURI_MOCK_EMIT__!("screenshot-session", {
        path: "C:/mock/frame3.rgba", width: window.innerWidth, height: window.innerHeight, selectable: false,
      });
    });
    await page.waitForTimeout(400);
    // 无手柄（整帧不可调整）、居中动作条出现。
    expect(await page.locator(".screenshot-handle").count()).toBe(0);
    await expect(page.locator(".screenshot-action-bar-center")).toBeVisible();
    // 标注工具画一笔成形。
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 300, 200, 420, 280);
    expect(await pixelAlpha(page, 360, 200)).toBeGreaterThan(0);
    // 标注语义下双击不确认。
    await page.mouse.dblclick(360, 240);
    expect(await invocations(page, "screenshot_copy_clipboard")).toHaveLength(0);
    // 回框选：双击任意处 = 复制整帧。
    await page.getByRole("button", { name: "框选" }).click();
    await page.mouse.dblclick(900, 600);
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(1);
    const [args] = await invocations(page, "screenshot_copy_clipboard");
    const viewport = page.viewportSize()!;
    expect(args.width).toBe(viewport.width);
    expect(args.height).toBe(viewport.height);
    expect(String(args.annotated)).toMatch(/^data:image\/png;base64,/);
  });

  test("缩放选区后确认：复制坐标随缩放后新框", async ({ page }) => {
    await bootSessionWithLog(page);
    await drag(page, 200, 150, 500, 350);
    // SE 手柄放大 +100,+80 → (200,150,400,280)。
    const hb = await page.locator(".screenshot-handle").nth(4).boundingBox();
    await page.mouse.move(hb!.x + 5, hb!.y + 5);
    await page.mouse.down();
    await page.mouse.move(hb!.x + 105, hb!.y + 85, { steps: 8 });
    await page.mouse.up();
    await page.mouse.dblclick(400, 300);
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(1);
    const [args] = await invocations(page, "screenshot_copy_clipboard");
    expect(args.x).toBe(200);
    expect(args.y).toBe(150);
    expect(args.width).toBe(400);
    expect(args.height).toBe(280);
  });

  test("Esc 取消后重新唤起：状态干净、旧笔画与工具选择不残留", async ({ page }) => {
    await bootSessionWithLog(page);
    await drag(page, 200, 150, 500, 350);
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 560, 120, 660, 190);
    await page.keyboard.press("Escape");
    await expect
      .poll(async () => (await invocations(page, "screenshot_cancel")).length, { timeout: 5000 })
      .toBe(1);
    // 重新唤起（真实顺序：收场 end → 新 session）。
    await page.evaluate(() => {
      const mockWindow = window as unknown as MockWindow;
      mockWindow.__TAURI_MOCK_EMIT__!("screenshot-session-end", null);
      mockWindow.__TAURI_MOCK_EMIT__!("screenshot-session", {
        path: "C:/mock/frame4.rgba", width: window.innerWidth, height: window.innerHeight, selectable: true,
      });
    });
    await page.waitForTimeout(400);
    expect(await page.locator(".screenshot-action-bar").count()).toBe(0);
    expect(await markupPixelCount(page)).toBe(0);
    // 工具已复位为框选：直接拖拽即重选（不会再画矩形）。
    await drag(page, 200, 150, 500, 350);
    expect(await pixelAlpha(page, 610, 155)).toBe(0);
    await expect(page.locator(".screenshot-action-bar")).toBeVisible();
  });

  test("标注画在选区外：确认时复制命令仍只带选区（合成自然裁剪）", async ({ page }) => {
    await bootSessionWithLog(page);
    await drag(page, 200, 150, 500, 350);
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 600, 120, 700, 200); // 完全在选区外
    await page.getByRole("button", { name: "框选" }).click();
    await page.mouse.dblclick(350, 250);
    await expect
      .poll(async () => (await invocations(page, "screenshot_copy_clipboard")).length, { timeout: 5000 })
      .toBe(1);
    const [args] = await invocations(page, "screenshot_copy_clipboard");
    expect(args.width).toBe(300);
    expect(String(args.annotated)).toMatch(/^data:image\/png;base64,/);
  });

  test("笔画级移动：回框选拖动已画矩形，原位消失新位出现（像素断言）", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 560, 120, 700, 220); // 选区上方画一笔（避开动作条）
    await page.getByRole("button", { name: "框选" }).click();
    // 抓住笔画拖 +60,+50。
    await drag(page, 630, 170, 690, 220);
    // 原边框线上无色、新边框线上有色（整框平移）。
    expect(await pixelAlpha(page, 630, 120)).toBe(0);
    expect(await pixelAlpha(page, 690, 170)).toBeGreaterThan(0);
  });

  test("绘制工具下直接抓线移动：不必切回框选（像素断言）", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 560, 120, 700, 220); // 选区上方画一笔（避开动作条）
    // 不切回框选：矩形工具悬停底边 = 移动光标，按住直接拖 +60,+50。
    await page.mouse.move(630, 220);
    await expect(page.locator(".screenshot-overlay")).toHaveAttribute("style", /cursor: move/);
    await drag(page, 630, 220, 690, 270);
    // 新边框线有色、原边框线无色（整框平移，非复制第二笔）。
    expect(await pixelAlpha(page, 690, 270)).toBeGreaterThan(0);
    expect(await pixelAlpha(page, 630, 220)).toBe(0);
  });

  test("箭头同理：绘制工具下抓住线身即可拖动（像素断言）", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "箭头" }).click();
    await drag(page, 560, 120, 700, 220); // 箭头 (560,120)→(700,220)
    // 线身中点悬停 = 移动光标；按住拖 +60,+50。
    await page.mouse.move(630, 170);
    await expect(page.locator(".screenshot-overlay")).toHaveAttribute("style", /cursor: move/);
    await drag(page, 630, 170, 690, 220);
    // 线身新中点有色、原中点无色（整笔平移）。
    expect(await pixelAlpha(page, 690, 220)).toBeGreaterThan(0);
    expect(await pixelAlpha(page, 630, 170)).toBe(0);
  });

  test("色盘：单按钮弹色盘，选绿画框像素即绿", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "标注颜色" }).click();
    await expect(page.locator(".screenshot-palette")).toBeVisible();
    await page.getByRole("button", { name: "标注颜色 #2f9e44" }).click();
    await expect(page.locator(".screenshot-palette")).toBeHidden(); // 选色即收盘
    await page.getByRole("button", { name: "矩形" }).click();
    await drag(page, 560, 120, 700, 220);
    // 框上边中点读回 RGB：绿通道显著、红蓝低（#2f9e44 = rgb(47,158,68)）。
    const rgb = await page.evaluate(() => {
      const canvas = document.querySelector(".screenshot-markup") as HTMLCanvasElement;
      const d = canvas.getContext("2d")!.getImageData(630, 120, 1, 1).data;
      return [d[0], d[1], d[2]];
    });
    expect(rgb[1]).toBeGreaterThan(120);
    expect(rgb[0]).toBeLessThan(100);
    expect(rgb[2]).toBeLessThan(110);
  });

  test("反向拖拽的中途预览即完整矩形（「一条线」回归锁）", async ({ page }) => {
    await startSession(page);
    await selectRegion(page);
    await page.getByRole("button", { name: "矩形" }).click();
    await page.mouse.move(760, 300);
    await page.mouse.down();
    await page.mouse.move(560, 140, { steps: 8 });
    await page.mouse.move(600, 180);
    await page.waitForTimeout(120); // 等 React 渲染最新预览帧
    const mid = await page.evaluate(() => {
      const canvas = document.querySelector(".screenshot-markup") as HTMLCanvasElement;
      const ctx = canvas.getContext("2d")!;
      const d = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
      let minX = 1e9, minY = 1e9, maxX = -1, maxY = -1;
      for (let y = 0; y < canvas.height; y++) {
        for (let x = 0; x < canvas.width; x++) {
          if (d[(y * canvas.width + x) * 4 + 3] > 0) {
            if (x < minX) minX = x;
            if (x > maxX) maxX = x;
            if (y < minY) minY = y;
            if (y > maxY) maxY = y;
          }
        }
      }
      return maxX < 0 ? null : { w: maxX - minX + 1, h: maxY - minY + 1 };
    });
    // 画布只有这一笔：中途预览必须是二维矩形（宽高都大）——
    // 「一条线」回归的话必有轴向只剩线宽。
    expect(mid!.w).toBeGreaterThan(100);
    expect(mid!.h).toBeGreaterThan(100);
    await page.mouse.up();
    await page.waitForTimeout(120);
    const final = await page.evaluate(() => {
      const canvas = document.querySelector(".screenshot-markup") as HTMLCanvasElement;
      const ctx = canvas.getContext("2d")!;
      const d = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
      let minX = 1e9, minY = 1e9, maxX = -1, maxY = -1;
      for (let y = 0; y < canvas.height; y++) {
        for (let x = 0; x < canvas.width; x++) {
          if (d[(y * canvas.width + x) * 4 + 3] > 0) {
            if (x < minX) minX = x;
            if (x > maxX) maxX = x;
            if (y < minY) minY = y;
            if (y > maxY) maxY = y;
          }
        }
      }
      return maxX < 0 ? null : { w: maxX - minX + 1, h: maxY - minY + 1 };
    });
    // 松手后与中途同一形态（预览/提交同锚同公式，不可能两态）。
    expect(final!.w).toBeCloseTo(mid!.w, -1);
    expect(final!.h).toBeCloseTo(mid!.h, -1);
  });

  test("翻译：命令带选区与目标语言，译文盖图层挂载且块区绘出浅色文字，Esc 先收层不收场", async ({ page }) => {
    await bootSessionWithLog(page);
    await selectRegion(page);
    // mock 的 screenshot_translate 回固定 payload：选区内一个块
    // {x:10,y:10,80x20, translated:"你好"}。点动作条第 5 钮。
    await page.getByRole("button", { name: "翻译" }).click();
    await expect(page.locator(".screenshot-translate-layer")).toBeVisible();
    const args = (await invocations(page, "screenshot_translate"))[0];
    expect(args).toMatchObject({ x: 200, y: 150, width: 300, height: 200, to: "zh-CN" });
    // 画好才亮握手：会话帧上屏后必有就绪回执（唤起黑闪修复链路）。
    expect((await invocations(page, "screenshot_overlay_ready")).length).toBeGreaterThanOrEqual(1);
    // 像素断言：mock 帧全黑（字节 0 填充），块背景取色即黑、译文配浅色
    // ——块矩形内出现亮像素只可能来自译文绘制（原图全黑）。
    const lightPixels = await page.evaluate(() => {
      const canvas = document.querySelector(".screenshot-translate-layer canvas") as HTMLCanvasElement;
      const ctx = canvas.getContext("2d")!;
      const d = ctx.getImageData(10, 10, 80, 20).data;
      let count = 0;
      for (let i = 0; i < d.length; i += 4) {
        if (d[i] + d[i + 1] + d[i + 2] > 300) count++;
      }
      return count;
    });
    expect(lightPixels).toBeGreaterThan(0);
    // Esc 先收层不收场（会话保持可继续框选），再按才是取消。
    await page.keyboard.press("Escape");
    await expect(page.locator(".screenshot-translate-layer")).toHaveCount(0);
    expect(await invocations(page, "screenshot_cancel")).toHaveLength(0);
    await page.keyboard.press("Escape");
    await expect
      .poll(async () => (await invocations(page, "screenshot_cancel")).length, { timeout: 5000 })
      .toBe(1);
  });
});
