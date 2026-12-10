// 设置页「采集」分区 e2e（采集三件套）：扩展配对卡、截图与贴图卡、
// 局域网分享卡的渲染与交互。截图/局域网的真实抓帧与监听 socket 在
// Rust 侧（单测覆盖），这里走 dev mock 验证 UI 链路：导航 → 三卡齐全
// → 截图快捷键读取缺省值 → 默认动作分段切换落库 → 局域网开关打开出
// 地址与二维码占位 → 端口编辑。
import { expect, test, type Page } from "@playwright/test";

async function openCollect(page: Page): Promise<void> {
  await page.goto("/?mockStrict=1");
  await expect(page.locator(".sidebar-nav-item").first()).toBeVisible();
  await page.locator(".sidebar-footer-item").filter({ hasText: "设置" }).click();
  await expect(page.locator(".settings-layout")).toBeVisible();
  await page.locator(".settings-cat-item").filter({ hasText: "采集" }).click();
}

test.describe("设置页采集分区", () => {
  test("三张卡齐全：配对码 chip、截图快捷键缺省值、局域网分享关态", async ({
    page,
  }: {
    page: Page;
  }) => {
    await openCollect(page);

    // ① 扩展配对卡：连接状态 + 配对码（MFBX- mono chip）。
    await expect(page.locator(".settings-card-subtitle").filter({ hasText: "浏览器扩展" })).toBeVisible();
    await expect(page.locator(".settings-collect-code").first()).toBeVisible();

    // ② 截图与贴图卡：快捷键缺省 Ctrl+Shift+A（mock 设置表与 schema 同源）。
    await expect(page.locator(".settings-card-subtitle").filter({ hasText: "截图与贴图" })).toBeVisible();
    await expect(page.locator(".shortcut-display").filter({ hasText: "Ctrl+Shift+A" })).toBeVisible();

    // ③ 局域网分享卡：默认关态（只有开关与端口行，无二维码）。
    await expect(page.locator(".settings-card-subtitle").filter({ hasText: "局域网分享" })).toBeVisible();
    const lanToggle = page.locator('[role="radiogroup"][aria-label="手机上传"]');
    await expect(lanToggle.locator('[role="radio"]').filter({ hasText: "关" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await expect(page.locator(".settings-lan-qr")).toHaveCount(0);
  });

  test("截图默认动作分段切换即时落库（mock set_setting 兑现）", async ({ page }: { page: Page }) => {
    await openCollect(page);
    const seg = page.locator('[role="radiogroup"][aria-label="默认动作"]');
    await expect(seg.locator('[role="radio"]').filter({ hasText: "入库" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
    await seg.locator('[role="radio"]').filter({ hasText: "贴图" }).click();
    await expect(seg.locator('[role="radio"]').filter({ hasText: "贴图" })).toHaveAttribute(
      "aria-checked",
      "true",
    );
  });

  test("局域网开关打开后出地址与二维码占位，端口可编辑应用", async ({ page }: { page: Page }) => {
    await openCollect(page);
    const lanToggle = page.locator('[role="radiogroup"][aria-label="手机上传"]');
    await lanToggle.locator('[role="radio"]').filter({ hasText: "开" }).click();

    // mock 打开即出地址（含口令）与白垫二维码占位。
    await expect(page.locator(".settings-collect-code").filter({ hasText: "http://192.168.1.23:52790" })).toBeVisible();
    await expect(page.locator(".settings-lan-qr img")).toBeVisible();

    // 端口改成 53790 并应用（mock 兑现 → 地址跟着变）。
    const portInput = page.locator(".settings-lan-port-input");
    await portInput.fill("53790");
    await page.locator(".ui-btn").filter({ hasText: "应用" }).click();
    await expect(
      page.locator(".settings-collect-code").filter({ hasText: "http://192.168.1.23:53790" }),
    ).toBeVisible();

    // 关回「关」→ 地址与二维码消失。
    await lanToggle.locator('[role="radio"]').filter({ hasText: "关" }).click();
    await expect(page.locator(".settings-lan-qr")).toHaveCount(0);
  });

  test("采集进度 toast：进行中 → 成功 4s 自动消失；失败驻留带重试", async ({
    page,
  }: {
    page: Page;
  }) => {
    await page.goto("/?mockStrict=1");
    await expect(page.locator(".sidebar-nav-item").first()).toBeVisible();

    const emit = (payload: Record<string, unknown>) =>
      page.evaluate((task) => {
        (window as unknown as { __TAURI_MOCK_EMIT__: (event: string, data: unknown) => void })
          .__TAURI_MOCK_EMIT__("collect-task-progress", task);
      }, payload);

    const base = {
      taskId: "e2e-collect-1",
      url: "https://example.com/video.m3u8",
      filename: "演示视频.mp4",
      group: "素材",
      phase: "下载中",
      received: 0,
      total: 0,
      error: "",
      resultPath: "",
    };

    // 进行中：toast 出现，标题为文件名。
    await emit({ ...base, state: "running" });
    const toast = page.locator(".api-toast").filter({ hasText: "演示视频.mp4" });
    await expect(toast).toBeVisible();

    // 完成：绿勾态文案（分组 · 已入库）。
    await emit({ ...base, state: "done", phase: "已完成", received: 1024, total: 1024, resultPath: "素材/演示视频.mp4" });
    await expect(toast).toContainText("素材");

    // 成功 4s 后自动消失。
    await expect(toast).toHaveCount(0, { timeout: 6000 });

    // 失败：驻留 + 重试按钮（mock collect_submit_manual 建新任务）。
    await emit({ ...base, taskId: "e2e-collect-2", state: "failed", phase: "", error: "网络中断" });
    const failedToast = page.locator(".api-toast").filter({ hasText: "网络中断" });
    await expect(failedToast).toBeVisible();
    await failedToast.locator("button").filter({ hasText: "重试" }).click();
    // 重试建了新任务 → 出现同名新 toast。
    await expect(page.locator(".api-toast").filter({ hasText: "演示视频.mp4" }).first()).toBeVisible();
  });
});
