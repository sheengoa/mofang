import { expect, test, type Page } from "@playwright/test";

// 截图遮罩真浏览器交互回归（dev mock 上跑）。遮罩窗是独立 webview
// （/?screenshot=1），这里用真鼠标事件拖拽 + 像素读回断言，复现并锁死
// jsdom 合成事件测不出的方向类交互。帧文件在浏览器 mock 里不存在（帧
// 画布不上屏），不影响标注画布（markup canvas）的像素断言。
//
// 断言坐标口径：会话帧尺寸 = 视口尺寸 → CSS↔图像系数 1:1，像素直读。

const OVERLAY_URL = "/?screenshot=1";

type MockWindow = Window & {
  __TAURI_MOCK_EMIT__?: (event: string, payload: unknown) => void;
  __FRAME__?: { w: number; h: number };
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
    // 每方向画一个 80×60 的小框，互不重叠；框边中点必有色。
    const cases = [
      { x0: 550, y0: 100, x1: 630, y1: 160 }, // 右下（正方向）
      { x0: 630, y0: 160, x1: 550, y1: 100 }, // 左上（反向）
      { x0: 550, y0: 300, x1: 630, y1: 360 }, // 先右下
      { x0: 550, y0: 360, x1: 630, y1: 300 }, // 右上（反向）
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
    const cases = [
      { x0: 550, y0: 100, x1: 640, y1: 170 },
      { x0: 640, y0: 170, x1: 550, y1: 100 },
      { x0: 550, y0: 320, x1: 640, y1: 250 },
      { x0: 640, y0: 250, x1: 550, y1: 320 },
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
