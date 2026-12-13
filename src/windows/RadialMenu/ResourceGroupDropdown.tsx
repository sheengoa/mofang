// 资源分组下拉：分组 chip 的子分组树菜单（portal 到 body，与 SchedulePanel
// 同一模式——面板在 body 层，点它不触发菜单空白收起；定位/开合/外点关闭/
// 搜索态过滤由 useRadialGroupMenu 计算，本组件只做渲染）。自 index.tsx
// 原样拆出（架构守卫规则 27 行数上限，2026-11-19 径向菜单搜索上线腾位）。
import { createPortal } from "react-dom";
import { useTranslation } from "react-i18next";
import { Icons } from "../../components/Icons";
import { GroupTwistButton } from "../../components/GroupTwistButton";
import { HighlightText } from "../../components/HighlightText";
import type { ResourceFolder } from "../../types";

interface ResourceGroupDropdownProps {
  /** 面板根节点 ref（useRadialGroupMenu 用于外点关闭判定与定位测量）。 */
  panelRef: React.RefObject<HTMLDivElement | null>;
  /** 视口定位；null 时面板挂载但不可见（等待测量后定位的一帧）。 */
  position: { left: number; top: number } | null;
  items: Array<{ folder: ResourceFolder; depth: number }>;
  collapsedPaths: string[];
  /** 下拉内分组搜索词（状态与过滤收口 useRadialGroupMenu）。 */
  searchQuery: string;
  onSearchChange: (value: string) => void;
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
  searchQuery,
  onSearchChange,
  activePath,
  onToggleCollapsed,
  onSwitch,
}: ResourceGroupDropdownProps) {
  const { t } = useTranslation();
  const searching = searchQuery.trim().length > 0;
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
      <input
        type="text"
        className="radial-menu-group-dropdown-search"
        value={searchQuery}
        placeholder={t("resources.searchGroup")}
        aria-label={t("resources.searchGroup")}
        onChange={(event) => onSearchChange(event.target.value)}
        onKeyDown={(event) => {
          // Esc 两段式——有词先清词（输入法合成中不拦，留给输入法撤销
          // 候选），无词不拦留给外层（外点/Esc 关下拉由 hook 管辖）。
          if (event.key === "Escape" && searchQuery && !event.nativeEvent.isComposing) {
            event.preventDefault();
            event.stopPropagation();
            onSearchChange("");
          }
        }}
      />
      {items.length === 0 ? (
        <div className="radial-menu-group-dropdown-empty">{t("resources.noGroupMatch")}</div>
      ) : (
        items.map(({ folder, depth }, index) => {
          const hasChildren = index > 0 && (folder.children ?? []).length > 0;
          // 搜索态强制全展开（过滤树已含祖先链），折叠标记只在常态读取。
          const collapsed = !searching && collapsedPaths.includes(folder.path);
          return (
            <div
              key={folder.path}
              className="resource-group-menu-entry"
              style={{ paddingLeft: `${8 + depth * 14}px` }}
            >
              {/* 根行（全部文件，index 0）不渲染折叠占位——它是唯一的
                  depth-0 虚根，没有同层兄弟需要对齐，占位按钮只贡献 20px
                  死左边距（实测内容起点被推到 39px/面板 220px）。同层
                  对齐场景在子行之间（叶子行靠占位与有子级行对齐），保留。 */}
              {index > 0 && (
                <GroupTwistButton
                  hasChildren={hasChildren}
                  collapsed={collapsed}
                  tabIndex={hasChildren ? 0 : -1}
                  onToggle={() => onToggleCollapsed(folder.path)}
                />
              )}
              <button
                type="button"
                className={`radial-menu-resource-group-menu-item${activePath === folder.path ? " selected" : ""}`}
                role="menuitem"
                aria-current={activePath === folder.path ? "page" : undefined}
                title={folder.path}
                onClick={() => onSwitch(folder.path)}
              >
                {Icons.resources}
                <span>
                  <HighlightText
                    text={depth === 0 ? t("resources.allFiles") : folder.name}
                    search={searching ? searchQuery.trim() : undefined}
                  />
                </span>
              </button>
            </div>
          );
        })
      )}
    </div>,
    document.body,
  );
}
