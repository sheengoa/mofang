// 设置页「存储」与「备份」分区 e2e：设置导航 + OCR「图片文字检索」开关
// 翻转（OCR 的全部前端面就这一个 Toggle——索引是纯后台线程无 UI，行为归
// Rust 单测）+ 备份密码输入落库交互（备份加密 UI，真机加密行为归
// backup.rs 单测；mock 下 set_setting 静默兑现）。
import { expect, test, type Page } from "@playwright/test";

async function openSettings(page: Page, section: string): Promise<void> {
  await page.goto("/?mockStrict=1");
  await expect(page.locator(".sidebar-nav-item").first()).toBeVisible();
  await page.locator(".sidebar-footer-item").filter({ hasText: "设置" }).click();
  await expect(page.locator(".settings-layout")).toBeVisible();
  await page.locator(".settings-cat-item").filter({ hasText: section }).click();
}

test.describe("设置页存储与备份", () => {
  test("OCR 图片文字检索开关翻转（Segmented 开/关两段）", async ({ page }: { page: Page }) => {
    await openSettings(page, "存储");
    const toggle = page.locator('[role="radiogroup"][aria-label="图片文字检索"]');
    await expect(toggle).toBeVisible();
    // 默认开（settingsStore 默认 true，mock 的 list_all_settings 缺键走
    // 默认）。
    await expect(toggle.locator('[role="radio"]').filter({ hasText: "开" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    // 点「关」→ 乐观置关并落库（mock no-op 兑现）。
    await toggle.locator('[role="radio"]').filter({ hasText: "关" }).click();
    await expect(toggle.locator('[role="radio"]').filter({ hasText: "关" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    // 点回「开」→ 恢复默认态。
    await toggle.locator('[role="radio"]').filter({ hasText: "开" }).click();
    await expect(toggle.locator('[role="radio"]').filter({ hasText: "开" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
  });

  test("备份分区渲染 + 备份密码输入失焦持久化", async ({ page }: { page: Page }) => {
    await openSettings(page, "备份");
    // 自动备份卡（目录/份数/立即备份）与手动导出卡都在。
    await expect(page.locator(".ui-btn").filter({ hasText: "导出到文件" })).toBeVisible();
    await expect(page.locator(".ui-btn").filter({ hasText: "立即备份" })).toBeVisible();

    // 备份密码（导出卡内，type=password）：输入失焦持久化——store 乐观
    // 更新后输入框值保持（draft 清空回落 store 值），即持久化链路已走。
    const passwordInput = page.locator('input[type="password"]').first();
    await expect(passwordInput).toBeVisible();
    await passwordInput.fill("e2e-passphrase");
    await passwordInput.blur();
    await expect(passwordInput).toHaveValue("e2e-passphrase");
  });
});
