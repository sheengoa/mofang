// 限流冷却倒计时心跳（画布设置的渠道行与生效渠道预览共用）：持有冷却
// 截止值（>0）时每秒走针。渲染期不读时钟（react-hooks/purity）：首帧
// now=0，layout effect 对表一次后修正——过期残留值同样对表后自然脱离
// 冷却态，不会常驻定时器。
import { useLayoutEffect, useState } from "react";

export function useCooldownNow(untilMs: number): number {
  const [now, setNow] = useState(0);
  useLayoutEffect(() => {
    if (untilMs <= 0) return;
    const t = Date.now();
    setNow(t);
    if (t >= untilMs) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [untilMs]);
  return now;
}

export const formatRemaining = (ms: number): string => {
  const total = Math.max(0, Math.ceil(ms / 1000));
  return `${Math.floor(total / 60)}:${String(total % 60).padStart(2, "0")}`;
};
