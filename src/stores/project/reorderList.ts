// 列表元素换位（纯函数）：剧集/场景/镜头等 move* 动作共用——本地先行换位
// 给即时反馈，失败靠重取或回滚恢复。
export function reorderList<T>(list: T[], from: number, to: number): T[] {
  const next = [...list];
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  return next;
}
