// 径向菜单 e2e 公共手脚：直开、深滚、换视图等待。等待一律以「内容信号」
// 为准（条目 id 序列/数量变化），不用裸 sleep——mockDelay 注入的 IPC 延迟
// 让「换视图等待期」有确定窗口，落地时刻仍须等真实内容翻转才算数。
import { expect, type Page } from "@playwright/test";

const LIST = ".radial-menu-list";
const ITEM = ".radial-menu-list .radial-menu-item";

/** 直开径向菜单（mock 常开 strict + 附加参数），等待呼出补发与首屏落地。 */
export async function openRadialMenu(page: Page, query = ""): Promise<void> {
  await page.goto(`/?radial=1&mockStrict=1${query}`);
  await expect(page.locator(".radial-menu-popup")).toBeVisible();
  await expect(page.locator(ITEM).first()).toBeVisible();
}

export function scrollTop(page: Page): Promise<number> {
  return page.evaluate(
    (selector) => document.querySelector<HTMLElement>(selector)?.scrollTop ?? -1,
    LIST,
  );
}

export function scrollDepth(page: Page): Promise<number> {
  return page.evaluate((selector) => {
    const list = document.querySelector<HTMLElement>(selector);
    return list ? list.scrollHeight - list.clientHeight : 0;
  }, LIST);
}

/** 视口顶起首条目 id 序列（前 3 条）：换视图内容落地的翻转信号。 */
export function topItemIds(page: Page): Promise<string> {
  return page.evaluate(
    (selector) =>
      Array.from(document.querySelectorAll(selector))
        .slice(0, 3)
        .map((el) => el.getAttribute("data-radial-item-id") ?? "")
        .join("|"),
    ITEM,
  );
}

export function itemCount(page: Page): Promise<number> {
  return page.evaluate(
    (selector) => document.querySelectorAll(selector).length,
    ITEM,
  );
}

/** 深滚（到底或指定深度）。Chromium 里程序赋值 scrollTop 会派发真实
 * scroll 事件（jsdom 不派发——这正是该类 bug 单测拦不住、需要 e2e 的
 * 根因），锚点监听随之捕获停留位置。返回可达深度供断言引用。 */
export async function deepScroll(page: Page, to: "bottom" | number = "bottom"): Promise<number> {
  const depth = await scrollDepth(page);
  expect(depth).toBeGreaterThan(200);
  await page.evaluate(
    ({ selector, to }) => {
      const list = document.querySelector<HTMLElement>(selector)!;
      list.scrollTop = to === "bottom" ? list.scrollHeight : to;
    },
    { selector: LIST, to },
  );
  await expect.poll(() => scrollTop(page), { timeout: 5_000 }).toBeGreaterThan(100);
  return depth;
}

/** 等换视图的新内容落地：条目 id 序列既不同于 before，且非空。 */
export async function waitForViewContent(page: Page, before: string): Promise<void> {
  await expect
    .poll(() => topItemIds(page), { timeout: 10_000, intervals: [100] })
    .not.toBe(before);
  await expect.poll(() => itemCount(page), { timeout: 5_000 }).toBeGreaterThan(0);
}

/** 切导航 tab 并等列表内容翻转（默认落 phrases tab，剪藏/资源场景先切）。 */
export async function switchTab(page: Page, tab: string): Promise<void> {
  const before = await topItemIds(page);
  await page.click(`[data-radial-nav="${tab}"]`);
  await waitForViewContent(page, before);
}

/** 归零断言：落地后回到顶部，且再等 600ms 不回跳（旧锚点残留会让位置
 * 在内容落地后的对位阶段回深滚位——单次瞬时断言测不出这种迟到回跳）。 */
export async function expectSettledTop(page: Page): Promise<void> {
  expect(await scrollTop(page)).toBe(0);
  await page.waitForTimeout(600);
  expect(await scrollTop(page)).toBe(0);
}
