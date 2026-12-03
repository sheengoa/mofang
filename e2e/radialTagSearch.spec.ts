// 径向菜单「标签名参与搜索」e2e：资源 tab 搜索词经后端链路（防抖透传
// list_clipboard_records 的 search 参数）命中标签名——真实后端 0.1.10
// 起标签进 resource_row_matches_query，mock 侧搜索过滤同步对齐后才可验。
// 关键词清空恢复全量（呼出/清词无残留是 0.1.7 定案的语义）。
import { expect, test, type Page } from "@playwright/test";
import { itemCount, openRadialMenu, switchTab } from "./radialHelpers";

const INPUT = ".radial-menu-search input";

test.describe("径向菜单标签搜索", () => {
  test("资源 tab 按标签名命中，清词恢复全量", async ({ page }: { page: Page }) => {
    await openRadialMenu(page);
    await switchTab(page, "resources");
    const baseline = await itemCount(page);
    expect(baseline).toBeGreaterThan(0);

    // 素材 = 库根视频记录 rec-video-1 的标签；正文/路径均不含「素材」，
    // 命中只能来自标签名路径。剪藏 tab 的正文命中不参与本 tab（资源域
    // category 过滤），恰好隔离出纯标签命中。
    const input = page.locator(INPUT);
    await input.click();
    await input.fill("素材");
    await expect
      .poll(() => itemCount(page), { timeout: 10_000 })
      .toBe(1);
    await expect(page.locator(".radial-menu-item").first()).toContainText("mock-clip");

    // 清词恢复全量（与基线一致，无过滤残留）。
    await input.fill("");
    await expect.poll(() => itemCount(page), { timeout: 10_000 }).toBe(baseline);
  });
});
