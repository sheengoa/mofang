// 全局搜索（Ctrl+K）e2e：面板开关与三域联合检索跑在真浏览器 + dev mock
// （mockStrict 全命令有实现；mock 搜索过滤含标签名，与真实后端
// resource_row_matches_query 对齐）。覆盖此前零浏览器覆盖的交互面：
// Ctrl+K 开关、防抖后端透传（标签名/正文关键词命中）、方向键导航、
// Enter 直达资源详情（跨页 pendingOpen 交接）、Esc 两段式。
import { expect, test, type Page } from "@playwright/test";

const PANEL = ".global-search-panel";
const INPUT = `${PANEL} input`;
const ROW = '[data-testid="global-search-row"]';

async function openMain(page: Page): Promise<void> {
  await page.goto("/?mockStrict=1");
  await expect(page.locator(".sidebar-nav-item").first()).toBeVisible();
}

async function openSearch(page: Page): Promise<void> {
  await page.keyboard.press("Control+k");
  await expect(page.locator(PANEL)).toBeVisible();
}

test.describe("全局搜索 Ctrl+K", () => {
  test("开关与空态提示", async ({ page }: { page: Page }) => {
    await openMain(page);
    await openSearch(page);
    await expect(page.locator(".global-search-empty")).toBeVisible();

    // 再按一次 Ctrl+K 关闭（开关语义），重开是全新空面板。
    await page.keyboard.press("Control+k");
    await expect(page.locator(PANEL)).toBeHidden();
    await openSearch(page);
    await expect(page.locator(".global-search-empty")).toBeVisible();
  });

  test("标签名参与检索：资源域按标签命中（与后端同语义）", async ({ page }: { page: Page }) => {
    await openMain(page);
    await openSearch(page);
    // 素材 = rec-video-1 的标签（内容不含「素材」，命中只能来自标签名
    // 路径——mock 搜索过滤补的 tags 匹配正是为本例准备）。剪藏域另有
    // 正文含「素材」的记录，两个分区都要出现。
    await page.locator(INPUT).fill("素材");
    await expect
      .poll(() => page.locator(ROW).count(), { timeout: 10_000 })
      .toBeGreaterThan(0);
    const resourceSection = page.locator(".global-search-section").filter({
      hasText: "资源",
    });
    await expect(
      resourceSection.locator(ROW).filter({ hasText: "mock-clip" }).first(),
    ).toBeVisible();
    await expect(
      page.locator(".global-search-section").filter({ hasText: "剪切板" }).locator(ROW).first(),
    ).toBeVisible();
  });

  test("三域联合：独占词只出短语分区，方向键导航", async ({ page }: { page: Page }) => {
    await openMain(page);
    await openSearch(page);
    // 「排期」只出现在短语「排期模板」——单分区渲染。
    await page.locator(INPUT).fill("排期");
    await expect.poll(() => page.locator(ROW).count(), { timeout: 10_000 }).toBe(1);
    await expect(page.locator(ROW).filter({ hasText: "排期模板" })).toBeVisible();
    await expect(page.locator(ROW).first()).toHaveClass(/is-selected/);

    // 方向键导航：多结果搜索（分镜在剪藏域多条命中）下移动选中行。
    await page.locator(INPUT).fill("分镜");
    await expect
      .poll(() => page.locator(ROW).count(), { timeout: 10_000 })
      .toBeGreaterThan(1);
    await page.keyboard.press("ArrowDown");
    await expect(page.locator(ROW).nth(1)).toHaveClass(/is-selected/);
    await page.keyboard.press("ArrowUp");
    await expect(page.locator(ROW).nth(0)).toHaveClass(/is-selected/);
  });

  test("Enter 直达资源详情（跨页交接），Esc 两段式（清词/关面板）", async ({ page }: { page: Page }) => {
    await openMain(page);
    // 从剪切板页起步：资源行的 Enter 交接要跨页切到资源页再开详情。
    await openSearch(page);
    await page.locator(INPUT).fill("素材");
    const resourceRow = page
      .locator(".global-search-section")
      .filter({ hasText: "资源" })
      .locator(ROW)
      .filter({ hasText: "mock-clip" })
      .first();
    await expect(resourceRow).toBeVisible({ timeout: 10_000 });

    // 选中资源行（mouse hover 即 setSelected）后 Enter 直达详情。
    await resourceRow.hover();
    await expect(resourceRow).toHaveClass(/is-selected/);
    await page.keyboard.press("Enter");
    await expect(page.locator(PANEL)).toBeHidden();
    await expect(page.locator(".resource-detail-page")).toBeVisible();

    // 退回列表再测 Esc 两段式：有关键词先清词面板保持，无关键词再关。
    await page.locator(".resource-back-button").click();
    await expect(page.locator(".resource-detail-page")).toBeHidden();
    await openSearch(page);
    await page.locator(INPUT).fill("分镜");
    await expect.poll(() => page.locator(ROW).count(), { timeout: 10_000 }).toBeGreaterThan(0);
    await page.keyboard.press("Escape");
    await expect(page.locator(INPUT)).toHaveValue("");
    await expect(page.locator(PANEL)).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator(PANEL)).toBeHidden();
  });
});
