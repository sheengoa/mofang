/** 卡片操作菜单的锚点：视口坐标下的矩形；右键菜单传 0×0 的点矩形。
 *  定义在基础层——CardActionMenu 与下面的换算函数共用，组件向下取用。 */
export interface CardActionMenuAnchor {
  left: number;
  top: number;
  right: number;
  bottom: number;
}

/** CardActionMenu 的触发钮锚点：按钮视口矩形直接换算（三卡同款）。 */
export function cardActionMenuAnchor(
  buttonRef: { current: { getBoundingClientRect(): DOMRect } | null },
): CardActionMenuAnchor | null {
  const rect = buttonRef.current?.getBoundingClientRect();
  return rect
    ? { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom }
    : null;
}
