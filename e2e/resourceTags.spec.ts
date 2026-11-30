// 资源库标签系统 e2e：过滤下拉、详情编辑、批量打标三条链路跑在真浏览器
// + dev mock（mock 侧真实维护标签内存态——list_all_tags 由映射实时推导，
// 写命令真实变更，strict 模式下全部命令有实现）。
//
// jsdom 单测测不出的类别：IosSelect 弹层定位与点击、乐观更新后的卡片
// 同步（store 修补跨组件生效）、批量条对话框全流程、中文输入外的 Enter
// 提交时序——这些是真 DOM/真布局/真事件派发下的集成面。
import { expect, test, type Page } from "@playwright/test";
import { openResourceFileView } from "./resourceHelpers";

const ITEM = ".resource-item[data-resource-item-id]";

function itemCount(page: Page): Promise<number> {
  return page.locator(ITEM).count();
}

/** 标签过滤下拉（过滤行内 label 为「标签」的 sort-control 壳）。 */
function tagFilterControl(page: Page) {
  return page
    .locator(".resource-filter-row .resource-sort-control")
    .filter({ hasText: "标签" });
}

test.describe("资源库标签", () => {
  test("①过滤下拉：按标签收窄、清除恢复", async ({ page }: { page: Page }) => {
    await openResourceFileView(page, "&mockStrict=1");
    // 基线动态取（种子总数随 mock 演进）。种子只给库根视频记录挂「素材」
    //（刻意避开 scripts 分组与批量深滚卡——滚动锚点 e2e 的卡片同构前提，
    // 见 mock 侧注释），过滤后精确剩 1 条。
    const baseline = await itemCount(page);

    await tagFilterControl(page).locator(".ios-select-trigger").click();
    await page.locator(".ios-select-option").filter({ hasText: "素材" }).click();
    await expect.poll(() => itemCount(page)).toBe(1);
    await expect(page.locator(ITEM).first().locator(".tag-chip").first()).toHaveText("素材");

    await tagFilterControl(page).locator(".ios-select-trigger").click();
    await page.locator(".ios-select-option").filter({ hasText: "全部标签" }).click();
    await expect.poll(() => itemCount(page)).toBe(baseline);
  });

  test("②详情编辑：新增标签乐观上屏并同步列表卡片", async ({ page }: { page: Page }) => {
    await openResourceFileView(page, "&mockStrict=1");
    // 首卡 = 剧本文件（mock 列表序首条，无预挂标签）→ 空态起步。
    await page.locator(ITEM).first().locator("article.resource-card").click();
    await expect(page.locator(".resource-detail-page")).toBeVisible();
    const tagsBlock = page.locator(".resource-tags-block");
    await expect(tagsBlock.locator(".resource-tags-empty")).toHaveText("还没有标签");

    // 输入新标签回车提交（非输入法合成态，Enter 直接生效）→ 乐观上屏。
    await page.locator(".resource-tags-input").fill("测试标签");
    await page.locator(".resource-tags-input").press("Enter");
    await expect(tagsBlock.locator(".tag-chip").filter({ hasText: "测试标签" })).toBeVisible();

    // 返回列表：store 本地修补让该卡片同步带新标签（免重载）。
    await page.locator(".resource-back-button").click();
    await expect(page.locator(".resource-detail-page")).toBeHidden();
    await expect(
      page.locator(ITEM).first().locator(".tag-chip").filter({ hasText: "测试标签" }),
    ).toBeVisible();
  });

  test("③批量打标：多选 → 对话框 → 应用 → 卡片带新标签", async ({ page }: { page: Page }) => {
    await openResourceFileView(page, "&mockStrict=1");
    await page.locator(".resource-selection-button").click();
    // 选择模式下点卡片 = 选中。
    await page.locator(ITEM).nth(0).locator("article.resource-card").click();
    await page.locator(ITEM).nth(1).locator("article.resource-card").click();
    await expect(page.locator(".batch-selection-bar")).toBeVisible();

    await page.locator(".batch-selection-bar").getByText("打标签").click();
    const dialog = page.locator(".resource-tag-dialog");
    await expect(dialog).toBeVisible();

    await dialog.locator(".resource-tags-input").fill("批量标签");
    await dialog.locator(".resource-tags-input").press("Enter");
    await expect(dialog.locator(".tag-chip").filter({ hasText: "批量标签" })).toBeVisible();

    await dialog.getByText("应用到 2 条").click();
    await expect(dialog).toBeHidden();

    // 前两张卡片都带新标签（对齐返回逐条修补列表）。
    await expect(
      page.locator(ITEM).nth(0).locator(".tag-chip").filter({ hasText: "批量标签" }),
    ).toBeVisible();
    await expect(
      page.locator(ITEM).nth(1).locator(".tag-chip").filter({ hasText: "批量标签" }),
    ).toBeVisible();
  });
});
