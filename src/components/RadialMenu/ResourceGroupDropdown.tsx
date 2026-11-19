// 资源分组下拉：分组 chip 的子分组树菜单（portal 到 body，与 SchedulePanel
// 同一模式——面板在 body 层，点它不触发菜单空白收起；定位/开合/外点关闭
// 由 useRadialGroupMenu 计算，本组件只做渲染）。自 index.tsx 原样拆出
// （架构守卫规则 27 行数上限，2026-11-19 径向菜单搜索上线腾位）。
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { Icons } from "../Icons";
import { GroupTwistButton } from "../GroupTwistButton";
import type { ResourceFolder } from "../../types";

interface ResourceGroupDropdownProps {
  /** 面板根节点 ref（useRadialGroupMenu 用于外点关闭判定与定位测量）。 */
  panelRef: React.RefObject<HTMLDivElement | null>;
  /** 视口定位；null 时面板挂载但不可见（等待测量后定位的一帧）。 */
  position: { left: number; top: number } | null;
  items: Array<{ folder: ResourceFolder; depth: number }>;
  collapsedPaths: string[];
  /** 当前浏览的分组路径（dropdown 内 selected 高亮）。 */
  activePath: string | null;
  onToggleCollapsed: (path: string) => void;
  onSwitch: (path: string) => void;
}

export default function ResourceGroupDropdown({
  panelRef,
  position,
  items,
  collapsedPaths,
  activePath,
  onToggleCollapsed,
  onSwitch,
}: ResourceGroupDropdownProps) {
  const { t } = useTranslation();
  return createPortal(
    <div
      ref={panelRef}
      className="radial-menu-resource-group-dropdown"
      role="menu"
      aria-label={t("resources.openSubfolders")}
      style={{
        left: position?.left ?? 0,
        top: position?.top ?? 0,
        visibility: position ? "visible" : "hidden",
      }}
      onClick={(event) => event.stopPropagation()}
    >
      {items.map(({ folder, depth }, index) => {
        const hasChildren = index > 0 && (folder.children ?? []).length > 0;
        const collapsed = collapsedPaths.includes(folder.path);
        return (
          <div
            key={folder.path}
            className="resource-group-menu-entry"
            style={{ paddingLeft: `${8 + depth * 14}px` }}
          >
            <GroupTwistButton
              hasChildren={hasChildren}
              collapsed={collapsed}
              tabIndex={hasChildren ? 0 : -1}
              onToggle={() => onToggleCollapsed(folder.path)}
            />
            <button
              type="button"
              className={`radial-menu-resource-group-menu-item${activePath === folder.path ? " selected" : ""}`}
              role="menuitem"
              aria-current={activePath === folder.path ? "page" : undefined}
              title={folder.path}
              onClick={() => onSwitch(folder.path)}
            >
              {Icons.resources}
              <span>{depth === 0 ? t("resources.allFiles") : folder.name}</span>
            </button>
          </div>
        );
      })}
    </div>,
    document.body,
  );
}
