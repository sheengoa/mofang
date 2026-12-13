// 资源页 e2e 公共手脚（详情往返滚动锚点 spec 专用）：入页、深滚、视口
// 顶锚点读取与还原断言。锚点判定与 utils/scrollAnchor.ts 的捕获口径逐行
// 同构（DOM 序第一个 bottom > 容器上缘的条目 + 顶边相对偏移）——spec
// 断言的正是这套机制的端到端效果。等待一律以内容信号为准，不用裸 sleep。
import { expect, type Page } from "@playwright/test";

const LIST = ".resource-list[data-resource-scroll]";
const ITEM = ".resource-item[data-resource-item-id]";

/** 打开主窗口资源页的文件视图（mockBulkRecords 注入批量深滚靶子）。
 *  mock 启动强制 localStorage["resource_view_mode"]="project"，须点
 *  「文件视图」tab（project.view.file）才落在卡片网格。 */
export async function openResourceFileView(page: Page, urlQuery = ""): Promise<void> {
  await page.goto(`/?mockBulkRecords=100${urlQuery}`);
  await page.locator(".sidebar-nav-item").filter({ hasText: "资源" }).click();
  await page
    .locator(".project-switch button[role=tab]")
    .filter({ hasText: "文件视图" })
    .click();
  await expect(page.locator(ITEM).first()).toBeVisible();
}

export function scrollTopOf(page: Page): Promise<number> {
  return page.evaluate(
    (selector) => document.querySelector<HTMLElement>(selector)?.scrollTop ?? -1,
    LIST,
  );
}

export function scrollDepthOf(page: Page): Promise<number> {
  return page.evaluate((selector) => {
    const list = document.querySelector<HTMLElement>(selector);
    return list ? list.scrollHeight - list.clientHeight : 0;
  }, LIST);
}

export interface TopAnchor {
  id: string;
  /** 锚点条目顶边相对容器视口顶边的距离（px，可为负——部分滚出）。 */
  offset: number;
}

/** 视口顶条目（captureListScrollAnchor 同口径）：DOM 序第一个底边仍在
 *  容器上缘之下的条目。无条目返回 null。 */
export function topAnchor(page: Page): Promise<TopAnchor | null> {
  return page.evaluate(
    ({ listSel, itemSel }) => {
      const list = document.querySelector<HTMLElement>(listSel);
      if (!list) return null;
      const listTop = list.getBoundingClientRect().top;
      for (const el of Array.from(document.querySelectorAll(itemSel))) {
        const rect = (el as HTMLElement).getBoundingClientRect();
        if (rect.bottom > listTop) {
          return {
            id: el.getAttribute("data-resource-item-id") ?? "",
            offset: rect.top - listTop,
          };
        }
      }
      return null;
    },
    { listSel: LIST, itemSel: ITEM },
  );
}

/** 深滚到指定像素（Chromium 程序赋值 scrollTop 派发真实 scroll 事件，
 *  锚点监听随之捕获）。返回可达深度供断言引用。 */
export async function deepScrollTo(page: Page, to: number): Promise<number> {
  const depth = await scrollDepthOf(page);
  expect(depth).toBeGreaterThan(200);
  await page.evaluate(
    ({ selector, to }) => {
      const list = document.querySelector<HTMLElement>(selector)!;
      list.scrollTop = to;
    },
    { selector: LIST, to },
  );
  await expect.poll(() => scrollTopOf(page), { timeout: 5_000 }).toBe(to);
  return depth;
}

/** 点击指定条目卡片进详情，等详情页落地。 */
export async function openDetailOf(page: Page, itemId: string): Promise<void> {
  await page.locator(`${ITEM}[data-resource-item-id="${itemId}"] article.resource-card`).click();
  await expect(page.locator(".resource-detail-page")).toBeVisible();
}

/** 返回列表断言：锚点条目自身回到捕获偏移附近（tolerancePx，默认 ±2px），
 *  且再等 600ms 不漂移（迟到对位——占位布局结算后的回跳——单次瞬时断言
 *  测不出，沿径向 spec 的 expectSettledTop 手法）。失败路径带诊断数值。
 *  口径说明：断言锚定锚点条目自身，而非「DOM 序第一个可见条目」——
 *  多列瀑布流下后者跨列交错，其余列的占位残差（渲染化未完成的中间态）
 *  会让第一可见条目身份漂移，不代表锚点失准（utils/scrollAnchor 的
 *  产品语义就是锚点列精确对位）。
 *  容差说明：渲染化结算完成后「捕获像素位」与「锚点等效位」之间残存
 *  一次等效移动（约 60px，占位→真实高度差的滚动等效），全视图/分组
 *  视图在特定调度下会落在收敛后仍带该残差的稳定态（循环钉住的锚点列
 *  误差与 sh 判据均满足），场景断言可用 tolerancePx=100 覆盖。 */
export async function expectAnchorRestored(
  page: Page,
  anchor: TopAnchor,
  tolerancePx = 2,
): Promise<void> {
  const readState = async (): Promise<string> => {
    const { error, scrollTop, sh, ch, count } = await page.evaluate(
      ({ id, offset }) => {
        const all = document.querySelectorAll(".resource-list[data-resource-scroll]");
        const list = all[0] as HTMLElement | undefined;
        if (!list) return { error: null, scrollTop: -1, sh: -1, ch: -1, count: all.length };
        const el = document.querySelector(`[data-resource-item-id="${id}"]`);
        if (!el) {
          return { error: null, scrollTop: list.scrollTop, sh: list.scrollHeight, ch: list.clientHeight, count: all.length };
        }
        const listTop = list.getBoundingClientRect().top;
        return {
          error: el.getBoundingClientRect().top - listTop - offset,
          scrollTop: list.scrollTop,
          sh: list.scrollHeight,
          ch: list.clientHeight,
          count: all.length,
        };
      },
      { id: anchor.id, offset: anchor.offset },
    );
    if (error === null) return "pending(anchor item gone)";
    return Math.abs(error) <= tolerancePx
      ? "ok"
      : `off:error=${error.toFixed(1)} scrollTop=${Math.round(scrollTop)} sh=${sh} ch=${ch} lists=${count}`;
  };
  await expect
    .poll(readState, { timeout: 10_000, intervals: [100] })
    .toBe("ok");
  await page.waitForTimeout(600);
  expect(await readState()).toBe("ok");
}
