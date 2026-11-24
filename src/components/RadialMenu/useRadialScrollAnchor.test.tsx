// @vitest-environment jsdom
import { afterEach, describe, expect, it } from "vitest";
import { useMemo, useRef } from "react";
import { cleanup, fireEvent, render } from "@testing-library/react";

const { useRadialScrollAnchor } = await import("./useRadialScrollAnchor");

type RectStub = { top: number; bottom: number };

function stubRect(element: HTMLElement, rect: RectStub) {
  element.getBoundingClientRect = () =>
    ({
      top: rect.top,
      bottom: rect.bottom,
      left: 0,
      right: 100,
      width: 100,
      height: rect.bottom - rect.top,
      x: 0,
      y: rect.top,
      toJSON: () => ({}),
    }) as DOMRect;
}

/** 真实链路挂载：滚动容器 + 条目（data-radial-item-id）+ 视图键/内容源
 *  变化的 rerender，与 index.tsx 的接线同构（items 新数组身份驱动
 *  layout effect；contentTag 模拟 records/phrases 载入完成换数组）。 */
function TestHost({
  viewKey,
  itemIds,
  contentTag,
}: {
  viewKey: string;
  itemIds: string[];
  contentTag: string;
}) {
  const listRef = useRef<HTMLDivElement | null>(null);
  const contentIds = useMemo(() => [contentTag], [contentTag]);
  useRadialScrollAnchor(listRef, viewKey, itemIds, contentIds);
  return (
    <div ref={listRef} data-testid="list">
      {itemIds.map((id) => (
        <div key={id} data-radial-item-id={id}>
          {id}
        </div>
      ))}
    </div>
  );
}

interface HostProps {
  viewKey: string;
  itemIds: string[];
  contentTag: string;
}

/** 按滚动后布局摆放条目矩形并同步像素滚动位置（jsdom 无真实排版）。 */
function layoutScrolled(list: HTMLElement, tops: Record<string, number>, scrollTop: number) {
  for (const [id, top] of Object.entries(tops)) {
    const item = list.querySelector<HTMLElement>(`[data-radial-item-id="${id}"]`);
    if (item) stubRect(item, { top, bottom: top + 120 });
  }
  stubRect(list, { top: 0, bottom: 400 });
  list.scrollTop = scrollTop;
}

function mountAndScrollTo(props: HostProps, scrollTop: number) {
  const { container, rerender } = render(<TestHost {...props} itemIds={[...props.itemIds]} />);
  const list = container.querySelector<HTMLElement>("[data-testid=list]")!;
  layoutScrolled(list, { a: -200, b: 12, c: 120 }, scrollTop);
  if (scrollTop > 0) fireEvent.scroll(list);
  return { list, rerender };
}

afterEach(cleanup);

describe("useRadialScrollAnchor（真实链路：视图键切换 × 锚点对位）", () => {
  it("视图切换（分组 → 全部）归零从头：等待期 scroll 事件不污染锚点", () => {
    // 分组视图滚到 300px 停在条目 b；切「全部」归零。真实浏览器里归零
    // 赋值本身与等待期用户滚动都会派发 scroll 事件，若照常捕获，旧内容
    // 顶条目 b 会登记到「全部」键名下；新内容到达后 b 仍存在（分组条目
    // ⊆ 全部），对位会把用户带去 b（408px）而非顶部。
    const { list, rerender } = mountAndScrollTo(
      { viewKey: "resources|分组A|", itemIds: ["a", "b", "c"], contentTag: "g1" },
      300,
    );
    expect(list.scrollTop).toBe(300);

    // 切「全部」：此刻列表仍是旧内容（后台加载未返回）——归零并冻结。
    rerender(<TestHost viewKey="resources||" itemIds={["a", "b", "c"]} contentTag="g1" />);
    expect(list.scrollTop).toBe(0);

    // 等待期的 scroll 事件（程序归零触发 + 用户手动滚动）必须被冻结。
    layoutScrolled(list, { a: -80, b: 60, c: 180 }, 240);
    fireEvent.scroll(list);

    // 新内容到达：从头捕获，不对位旧停留条目；位置保持在顶部。
    layoutScrolled(list, { a: 0, b: 120, c: 240 }, 0);
    rerender(<TestHost viewKey="resources||" itemIds={["a", "b", "c", "d"]} contentTag="g2" />);
    expect(list.scrollTop).toBe(0);
  });

  it("同视图内容更新（粘贴重排/后台刷新）仍按锚点找回位置", () => {
    const { list, rerender } = mountAndScrollTo(
      { viewKey: "resources|分组A|", itemIds: ["a", "b", "c"], contentTag: "g1" },
      300,
    );
    // 重排后 b 移到 top=40 处：对位应把 scrollTop 调到 +28 把 b 摆回 12px 偏移。
    layoutScrolled(list, { a: -172, b: 40, c: 160 }, 300);
    rerender(<TestHost viewKey="resources|分组A|" itemIds={["c", "b", "a"]} contentTag="g1b" />);
    expect(list.scrollTop).toBe(328);
  });

  it("切换后切回原视图：旧锚点已作废，内容落位后从顶捕获而非回旧位置", () => {
    // 缺陷回归钉：换视图分支若不作废旧锚点，锚点会活过整个等待期——
    // 切回原视图（键恰好匹配）时 settle 落位把切换前的停留位置应用回去。
    const { list, rerender } = mountAndScrollTo(
      { viewKey: "resources|分组A|", itemIds: ["a", "b", "c"], contentTag: "g1" },
      300,
    );
    // 分组A → 全部 → 等待期 → 切回分组A
    rerender(<TestHost viewKey="resources||" itemIds={["a", "b", "c"]} contentTag="g1" />);
    expect(list.scrollTop).toBe(0);
    rerender(<TestHost viewKey="resources|分组A|" itemIds={["a", "b", "c"]} contentTag="g1" />);
    expect(list.scrollTop).toBe(0);
    // 分组A 内容落位（id 序列不变、内容源换新数组）：必须停在顶部。
    layoutScrolled(list, { a: 0, b: 120, c: 240 }, 0);
    rerender(<TestHost viewKey="resources|分组A|" itemIds={["a", "b", "c"]} contentTag="g2" />);
    expect(list.scrollTop).toBe(0);
  });

  it("等待期内连续换视图：改挂新键继续等，最终内容落地后从顶捕获", () => {
    const { list, rerender } = mountAndScrollTo(
      { viewKey: "resources|分组A|", itemIds: ["a", "b", "c"], contentTag: "g1" },
      300,
    );
    rerender(<TestHost viewKey="resources||" itemIds={["a", "b", "c"]} contentTag="g1" />);
    expect(list.scrollTop).toBe(0);
    // 未等「全部」内容返回又切「分组B」：冻结改挂新键，保持顶部。
    rerender(<TestHost viewKey="resources|分组B|" itemIds={["a", "b", "c"]} contentTag="g1" />);
    expect(list.scrollTop).toBe(0);
    // 「分组B」内容到达：从顶捕获，不续接任何旧位置。
    layoutScrolled(list, { a: 0, b: 120, c: 240 }, 0);
    rerender(<TestHost viewKey="resources|分组B|" itemIds={["a", "c"]} contentTag="g3" />);
    expect(list.scrollTop).toBe(0);
  });
});
