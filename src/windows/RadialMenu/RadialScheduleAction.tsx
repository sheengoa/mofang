// 径向条目「定时粘贴」动作钮：RadialItemAction 是动作按钮唯一出口
// （架构守卫规则 17——基类挂载与冒泡拦截不可绕过），本组件只传修饰类
// 与时钟图标，条目 JSX 里保持单行使用以守住 index.tsx 行数预算。
import type { ComponentProps } from "react";
import RadialItemAction from "./RadialItemAction";
import { Icons } from "../../components/Icons";

export default function RadialScheduleAction({
  onClick,
  ...rest
}: ComponentProps<typeof RadialItemAction>) {
  return (
    <RadialItemAction
      className="radial-menu-item-schedule"
      data-radial-item-schedule
      {...rest}
      onClick={onClick}
    >
      {Icons.clock}
    </RadialItemAction>
  );
}
