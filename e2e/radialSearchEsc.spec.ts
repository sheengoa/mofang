// 径向菜单搜索框 Esc 两段式 e2e：有关键词先清词且菜单不收（input 级
// stopPropagation 拦住 document 的「Esc 收起菜单」），无关键词才收起。
// 真实按键派发链（keydown 从 input 冒泡到 document）只有浏览器能验——
// 单测验证了 handler 语义，本文件验证拦截在真实传播链上成立。
import { expect, test, type Page } from "@playwright/test";
import { openRadialMenu, switchTab } from "./radialHelpers";

test.describe("径向菜单搜索 Esc 两段式", () => {
  test("有关键词 Esc 清词不收菜单，无关键词 Esc 收起菜单", async ({ page }: { page: Page }) => {
    await openRadialMenu(page);
    await switchTab(page, "clipboard");
    const input = page.locator(".radial-menu-search input");
    await input.click();
    await input.fill("分镜");
    await expect(page.locator(".radial-menu-search")).toHaveClass(/has-value/);

    // 第一段：清词，菜单保持
    await page.keyboard.press("Escape");
    await expect(input).toHaveValue("");
    await expect(page.locator(".radial-menu-search")).not.toHaveClass(/has-value/);
    await expect(page.locator(".radial-menu-popup")).toBeVisible();

    // 第二段：无关键词，冒泡收起菜单
    await page.keyboard.press("Escape");
    await expect(page.locator(".radial-menu-overlay")).toHaveClass(/radial-menu-hidden/);
  });
});
