// 列表滚动锚点：后台事件会整窗替换列表数据（粘贴使用重排、资源增删、
// 打开菜单刷新），视口上方的行集合一旦变化，WebKitGTK 没有 scroll
// anchoring，用户停留的内容就被顶走，感知为「停留位置被重置」。这里
// 把「视口顶条目 + 偏移」显式记住，同视图内容更新后重新对位；视图
// 本身切换（tab/类别/分组）时不恢复。主窗口资源页的 pendingScrollTopRef
// 是同一问题的像素级兜底，详情往返（列表整体重挂载）另用条目级精确
// 对位（守卫：规则 21）。

export interface ListScrollAnchor {
  /** 视图标识：tab/类别/分组拼串，视图切换后锚点作废。 */
  viewKey: string;
  /** 视口顶（部分可见也算）条目的标识；列表无条目时为 null。 */
  itemId: string | null;
  /** 锚点条目顶边相对容器视口顶边的距离（px）。 */
  offsetInViewport: number;
  /** 捕获时的像素滚动位置：锚点条目已不存在时兜底恢复用。 */
  scrollTop: number;
}

/** 条目收集：缺省扫描容器直接子元素（径向菜单扁平列表）；嵌套列表
 * （资源页卡片网格 .resource-column > .resource-item）传条目携带的
 * data 属性名，按 `[attr]` 深度匹配。 */
function collectItems(container: HTMLElement, itemAttribute?: string): HTMLElement[] {
  if (itemAttribute === undefined) {
    return Array.from(container.children) as HTMLElement[];
  }
  return Array.from(container.querySelectorAll<HTMLElement>(`[${itemAttribute}]`));
}

/** 条目 id 读取：与 collectItems 的识别方式一一对应。 */
function itemIdOf(element: HTMLElement, itemAttribute?: string): string | null {
  if (itemAttribute === undefined) return element.dataset?.radialItemId ?? null;
  return element.getAttribute(itemAttribute);
}

/** 捕获容器当前的滚动锚点。容器为空返回 null。 */
export function captureListScrollAnchor(
  container: HTMLElement | null,
  viewKey: string,
  itemAttribute?: string,
): ListScrollAnchor | null {
  if (!container) return null;
  const containerTop = container.getBoundingClientRect().top;
  let itemId: string | null = null;
  let offsetInViewport = 0;
  for (const element of collectItems(container, itemAttribute)) {
    const id = itemIdOf(element, itemAttribute);
    if (!id) continue;
    const rect = element.getBoundingClientRect();
    // 第一个底边仍在容器上缘之下的条目即视口顶条目（上方条目已滚出）。
    if (rect.bottom > containerTop) {
      itemId = id;
      offsetInViewport = rect.top - containerTop;
      break;
    }
  }
  return { viewKey, itemId, offsetInViewport, scrollTop: container.scrollTop };
}

/** 恢复锚点：找到锚点条目并把它的视口位置摆回捕获时的偏移；条目已
 * 不存在时退回像素位置（浏览器自行钳制）。viewKey 不匹配视为视图已
 * 切换，不动滚动位置。返回是否按条目精确对位。 */
export function applyListScrollAnchor(
  container: HTMLElement | null,
  anchor: ListScrollAnchor | null,
  viewKey: string,
  itemAttribute?: string,
): boolean {
  if (!container || !anchor || anchor.viewKey !== viewKey) return false;
  if (anchor.itemId !== null) {
    const containerTop = container.getBoundingClientRect().top;
    for (const element of collectItems(container, itemAttribute)) {
      if (itemIdOf(element, itemAttribute) !== anchor.itemId) continue;
      const delta = element.getBoundingClientRect().top - containerTop;
      container.scrollTop += delta - anchor.offsetInViewport;
      return true;
    }
  }
  container.scrollTop = anchor.scrollTop;
  return false;
}

/** 锚点条目当前视口位置相对捕获偏移的偏差（px）。条目缺失返回 null。 */
function anchoredOffsetError(
  container: HTMLElement,
  anchor: ListScrollAnchor,
  itemAttribute?: string,
): number | null {
  if (anchor.itemId === null) return null;
  const containerTop = container.getBoundingClientRect().top;
  for (const element of collectItems(container, itemAttribute)) {
    if (itemIdOf(element, itemAttribute) !== anchor.itemId) continue;
    return element.getBoundingClientRect().top - containerTop - anchor.offsetInViewport;
  }
  return null;
}

/** 收敛式恢复：每帧检查锚点偏差，超过 2px 就再对位，直到连续 settleFrames
 *  帧稳定（或 maxFrames 兜底）；收敛后再以低频巡检钉住一段时间。为什么
 *  不能只对位一次——content-visibility 的渲染化是**阶梯式批次**结算：
 *  卡片占位高度（contain-intrinsic-size）与真实高度（aspect-ratio 推导）
 *  相差 ~250px/卡，详情往返列表重挂载后「auto 高度记忆」清零，批次结算
 *  的间隔可达数百毫秒——连续几帧安静不代表结束，单次对位（乃至只盯
 *  rAF 帧的收敛）都会在下一批渲染化后再次被顶走且无人再修（e2e
 *  resourceDetailScrollAnchor 实测：收敛退出后锚点仍漂走 63px 稳定不归）。
 *  条目缺失（已删除）走像素兜底位，同样钉回。收敛后每 250ms 巡检一次，
 *  仍超阈再修；用户一旦滚动/按键/按下指针立即停手（此后位置是用户的
 *  选择，与一次性对位「之后不干预」语义一致），巡检窗口最长 5s。
 *  返回 stop 函数（React effect 卸载时取消待帧与巡检）。 */
export function applyListScrollAnchorUntilSettled(
  container: HTMLElement | null,
  anchor: ListScrollAnchor | null,
  viewKey: string,
  itemAttribute?: string,
  options?: {
    maxFrames?: number;
    settleFrames?: number;
    onSettled?: (frames: number) => void;
  },
): () => void {
  if (!container || !anchor || anchor.viewKey !== viewKey) return () => {};
  const maxFrames = options?.maxFrames ?? 600;
  const settleNeeded = options?.settleFrames ?? 5;
  let frame = 0;
  let settledCount = 0;
  let lastScrollHeight = -1;
  let raf = 0;
  let patrolTimer = 0;
  let stopped = false;

  const stop = () => {
    stopped = true;
    cancelAnimationFrame(raf);
    window.clearTimeout(patrolTimer);
    window.removeEventListener("wheel", interactStop);
    window.removeEventListener("pointerdown", interactStop);
    window.removeEventListener("touchstart", interactStop);
    window.removeEventListener("keydown", interactStop);
  };
  // 用户交互即停巡检：锚点只负责「详情返回瞬间的位置恢复」，用户滚动
  // 之后去哪是用户的选择。
  function interactStop() {
    stop();
  }

  const patrol = () => {
    if (stopped) return;
    if (!container.isConnected) {
      stop();
      return;
    }
    const error = anchoredOffsetError(container, anchor, itemAttribute);
    if (error === null) {
      if (Math.abs(container.scrollTop - anchor.scrollTop) > 2) {
        container.scrollTop = anchor.scrollTop;
      }
    } else if (Math.abs(error) > 2) {
      container.scrollTop += error;
    }
    patrolTimer = window.setTimeout(patrol, 250);
  };
  const startPatrol = () => {
    window.addEventListener("wheel", interactStop, { passive: true });
    window.addEventListener("pointerdown", interactStop, { passive: true });
    window.addEventListener("touchstart", interactStop, { passive: true });
    window.addEventListener("keydown", interactStop);
    patrolTimer = window.setTimeout(patrol, 250);
  };

  const tick = () => {
    if (stopped) return;
    frame += 1;
    if (!container.isConnected || frame > maxFrames) {
      options?.onSettled?.(frame);
      startPatrol();
      return;
    }
    const error = anchoredOffsetError(container, anchor, itemAttribute);
    if (error === null) {
      // 条目缺失：像素兜底位被渲染化顶走就拉回。
      if (Math.abs(container.scrollTop - anchor.scrollTop) > 2) {
        container.scrollTop = anchor.scrollTop;
        settledCount = 0;
      } else {
        settledCount += 1;
      }
    } else if (Math.abs(error) > 2) {
      container.scrollTop += error;
      settledCount = 0;
    } else {
      settledCount += 1;
    }
    // 稳定判据必须含 scrollHeight：锚点列钉住 ≠ 整网格结算完——瀑布流
    // 各列的占位→真实高度差只体现为 scrollHeight 渐进增长，此时其余列
    // 与捕获几何不一致（e2e 实测锚点列连续 5 帧误差 ≤2 而 col0 视口顶
    // 条目身份仍与捕获不同）。sh 稳定（渲染化完成）后，整网格几何回到
    // 与捕获一致，最后一次对位即全列归位。
    if (container.scrollHeight !== lastScrollHeight) {
      lastScrollHeight = container.scrollHeight;
      settledCount = 0;
    }
    if (settledCount >= settleNeeded) {
      options?.onSettled?.(frame);
      startPatrol();
      return;
    }
    raf = requestAnimationFrame(tick);
  };
  raf = requestAnimationFrame(tick);
  return stop;
}
