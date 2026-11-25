// 径向菜单滚动锚点 e2e（0.1.7「换视图滚动残留」回归固化）。
//
// jsdom 拦不住这类 bug 的三个根因：程序归零/赋值不派发 scroll 事件（锚点
// 监听捕获不到）、无真实异步 IPC（等待期不存在）、无真实布局（滚动深度
// 不存在）。以下场景在 Chromium 里复刻真机操作时序：
//   ①换视图（分类/分组）即归零，往返切换不残留旧停留位；
//   ②等待期（mockDelay 构造 IPC 在途窗口）连切改挂新键，落地归零；
//   ③等待期用户滚动不污染新视图锚点，落地归零不回跳；
//   ④同视图内容替换（粘贴重排/后台刷新）按「顶条目+偏移」精确保位。
import { expect, test, type Page } from "@playwright/test";
import {
  deepScroll,
  expectSettledTop,
  openRadialMenu,
  scrollTop,
  switchTab,
  topItemIds,
  waitForViewContent,
} from "./radialHelpers";

const BULK = "&mockBulkRecords=40";
// IPC 延迟：等待期窗口 500ms，落地断言前等 1500ms（3 倍裕量）。
const DELAY = "&mockDelay=list_clipboard_records:500";
const SETTLE_MS = 1_500;

test.describe("径向菜单滚动锚点", () => {
  test("①剪藏分类切换归零，往返不残留", async ({ page }: { page: Page }) => {
    await openRadialMenu(page, BULK);
    await switchTab(page, "clipboard");
    await deepScroll(page);

    // 全部 → 文本：新内容落地后必须从顶部开始
    const beforeText = await topItemIds(page);
    await page.click('.radial-menu-category-chip[data-radial-category="text"]');
    await waitForViewContent(page, beforeText);
    await expectSettledTop(page);

    // 文本 → 全部：往返切换，旧「全部」停留深度不得回归
    const beforeAll = await topItemIds(page);
    await page.click('.radial-menu-category-chip[data-radial-category="all"]');
    await waitForViewContent(page, beforeAll);
    await expectSettledTop(page);
  });

  test("②资源分组深滚切换归零，往返不残留", async ({ page }: { page: Page }) => {
    await openRadialMenu(page, BULK);
    await switchTab(page, "resources");
    await deepScroll(page);

    // 全部资源 → scripts 分组：落地归零
    const beforeGroup = await topItemIds(page);
    await page.click('.radial-menu-resource-groups button[title="scripts"]');
    await waitForViewContent(page, beforeGroup);
    await expectSettledTop(page);

    // scripts → 全部资源：往返，旧深度不得回归
    const beforeAll = await topItemIds(page);
    await page.click('[data-radial-category="all-resources"]');
    await waitForViewContent(page, beforeAll);
    await expectSettledTop(page);
  });

  test("③等待期连切改挂新键，落地归零", async ({ page }: { page: Page }) => {
    await openRadialMenu(page, BULK + DELAY);
    await switchTab(page, "clipboard");
    await deepScroll(page);

    // 等待期内连切：文本（挂 pending）→ 全部（改挂回原键）。落地内容与
    // 切换前同视图（id 序列相同），无内容翻转信号，按延迟倍量等待落地。
    await page.click('.radial-menu-category-chip[data-radial-category="text"]');
    await page.click('.radial-menu-category-chip[data-radial-category="all"]');
    await page.waitForTimeout(SETTLE_MS);
    await expectSettledTop(page);
  });

  test("④等待期用户滚动不污染新视图锚点", async ({ page }: { page: Page }) => {
    await openRadialMenu(page, BULK + DELAY);
    await switchTab(page, "clipboard");
    await deepScroll(page);

    // 切文本进入等待期（此时滚动已被冻结捕获），用户仍滚动旧内容——
    // 不得把旧停留条目登记到新视图键名下，落地后必须停在顶部。
    await page.click('.radial-menu-category-chip[data-radial-category="text"]');
    await page.evaluate(() => {
      const list = document.querySelector<HTMLElement>(".radial-menu-list")!;
      list.scrollTop += 300;
    });
    await page.waitForTimeout(SETTLE_MS);
    await expectSettledTop(page);
  });

  test("⑤同视图内容替换精确保位", async ({ page }: { page: Page }) => {
    await openRadialMenu(page, BULK + DELAY);
    await switchTab(page, "clipboard");
    await deepScroll(page, 800);
    const before = await scrollTop(page);
    expect(before).toBeGreaterThan(100);

    // 同视图刷新（clipboard-record-updated → reloadLoadedWindow）：内容
    // 未变、视图键未变，锚点应按「顶条目+偏移」原位对回。
    await page.evaluate(() => {
      (window as unknown as {
        __TAURI_MOCK_EMIT__: (event: string, payload: unknown) => void;
      }).__TAURI_MOCK_EMIT__("clipboard-record-updated", "clip-bulk-db-1");
    });
    await page.waitForTimeout(SETTLE_MS);
    const after = await scrollTop(page);
    expect(Math.abs(after - before)).toBeLessThanOrEqual(40);
    await page.waitForTimeout(600);
    expect(Math.abs((await scrollTop(page)) - before)).toBeLessThanOrEqual(40);
  });
});
