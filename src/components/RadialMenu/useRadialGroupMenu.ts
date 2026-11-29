// 径向菜单资源分组下拉：子分组折叠展平、下拉定位（锚点矩形 + 视口
// 收拢）与外点/几何变化关闭。自 index.tsx 拆出（2026-11-14，架构守卫
// 规则 27 行数上限）；分组数据、下拉开合状态与两个挂载 ref 由 index
// 注入（下拉与工具行/径向条目共用同一分组实况）。

import { useCallback, useEffect, useMemo, useState } from "react";
import {
  collectResourceFolderParentPaths,
  filterResourceFoldersByQuery,
  findResourceFolder,
  flattenResourceFolders,
  flattenResourceFoldersVisible,
} from "../../domain/groups";
import type { ResourceFolder } from "../../types";

export function useRadialGroupMenu({
  resourceGroups,
  resourceGroupMenuPath,
  collapsedGroupPaths,
  setCollapsedGroupPaths,
  setResourceGroupMenuPath,
  setResourceGroupMenuPosition,
  resourceGroupMenuRef,
  resourceGroupMenuAnchorRef,
}: {
  resourceGroups: ResourceFolder[];
  resourceGroupMenuPath: string | null;
  collapsedGroupPaths: string[];
  /** 与 useState 一致：既收直接数组（openResourceGroupMenu 播种），也收 updater。 */
  setCollapsedGroupPaths: (update: string[] | ((current: string[]) => string[])) => void;
  setResourceGroupMenuPath: (path: string | null) => void;
  setResourceGroupMenuPosition: (position: { left: number; top: number } | null) => void;
  resourceGroupMenuRef: { current: HTMLDivElement | null };
  resourceGroupMenuAnchorRef: { current: HTMLButtonElement | null };
}) {
  const resourceFolderGroups = resourceGroups.filter((group) => group.name !== "");
  const resourceGroupMenuFolder = resourceGroupMenuPath
    ? findResourceFolder(resourceFolderGroups, resourceGroupMenuPath)
    : null;
  // 下拉内分组搜索：本地过滤（树已全量在手），状态收口本 hook——下拉
  // 关闭/切换下钻分组即清词，重开总是干净的默认态。
  const [groupSearchQuery, setGroupSearchQuery] = useState("");
  const trimmedGroupSearch = groupSearchQuery.trim();
  const groupSearching = trimmedGroupSearch.length > 0;
  // 折叠展平：根行（全部文件）不参与折叠，其下各行可收起后代。
  // 搜索态：过滤子树（命中项连同祖先链保留）强制全展开渲染——祖先链
  // 展开是派生结果，不写入折叠集合，清词即恢复折叠记忆。
  const collapsedGroupSet = useMemo(() => new Set(collapsedGroupPaths), [collapsedGroupPaths]);
  const resourceGroupMenuItems = useMemo(() => {
    if (!resourceGroupMenuFolder) return [];
    if (groupSearching) {
      return flattenResourceFolders(filterResourceFoldersByQuery([resourceGroupMenuFolder], trimmedGroupSearch));
    }
    return [
      { folder: resourceGroupMenuFolder, depth: 0 },
      ...flattenResourceFoldersVisible(resourceGroupMenuFolder.children ?? [], collapsedGroupSet, 1),
    ];
  }, [collapsedGroupSet, groupSearching, resourceGroupMenuFolder, trimmedGroupSearch]);

  const toggleResourceGroupCollapsed = useCallback((path: string) => {
    setCollapsedGroupPaths((current) => (
      current.includes(path)
        ? current.filter((path2) => path2 !== path)
        : [...current, path]
    ));
  }, [setCollapsedGroupPaths]);

  // 打开某分组的子分组下拉：播种默认全折叠（该分组子树范围，用户按需
  // 自行展开）+ 清词——每次打开都是干净的默认态，不带上次的展开/搜索
  // 残留。anchor 由 chevron onClick 传入（挂载 ref 回调之外须同步赋值，
  // 首帧定位测量依赖它）。
  const openResourceGroupMenu = useCallback((group: ResourceFolder, anchor: HTMLButtonElement) => {
    setCollapsedGroupPaths(collectResourceFolderParentPaths(group.children ?? []));
    setGroupSearchQuery("");
    resourceGroupMenuAnchorRef.current = anchor;
    setResourceGroupMenuPosition(null);
    setResourceGroupMenuPath(group.path);
  }, [resourceGroupMenuAnchorRef, setCollapsedGroupPaths, setResourceGroupMenuPath, setResourceGroupMenuPosition]);

  const closeResourceGroupMenu = useCallback(() => {
    setResourceGroupMenuPath(null);
    setResourceGroupMenuPosition(null);
    setGroupSearchQuery("");
  }, [setResourceGroupMenuPath, setResourceGroupMenuPosition]);

  const updateResourceGroupMenuPosition = useCallback(() => {
    const anchor = resourceGroupMenuAnchorRef.current;
    if (!anchor) return;
    const anchorRect = anchor.getBoundingClientRect();
    const menuRect = resourceGroupMenuRef.current?.getBoundingClientRect();
    const menuWidth = menuRect?.width ?? 220;
    const menuHeight = menuRect?.height ?? 0;
    const viewportPadding = 8;
    const left = Math.max(
      viewportPadding,
      Math.min(anchorRect.left, window.innerWidth - menuWidth - viewportPadding),
    );
    const top = anchorRect.bottom + 6 + menuHeight <= window.innerHeight - viewportPadding
      ? anchorRect.bottom + 6
      : Math.max(viewportPadding, anchorRect.top - menuHeight - 6);
    setResourceGroupMenuPosition({ left, top });
  }, [resourceGroupMenuAnchorRef, resourceGroupMenuRef, setResourceGroupMenuPosition]);

  useEffect(() => {
    if (!resourceGroupMenuPath) return;

    let frame: number | null = null;
    const schedulePositionUpdate = () => {
      if (frame !== null) window.cancelAnimationFrame(frame);
      frame = window.requestAnimationFrame(() => {
        frame = null;
        updateResourceGroupMenuPosition();
      });
    };
    const handlePointerDown = (event: MouseEvent) => {
      const target = event.target as Node;
      if (resourceGroupMenuRef.current?.contains(target)) return;
      if (resourceGroupMenuAnchorRef.current?.contains(target)) return;
      closeResourceGroupMenu();
    };

    document.addEventListener("mousedown", handlePointerDown);
    window.addEventListener("resize", schedulePositionUpdate);
    window.addEventListener("scroll", schedulePositionUpdate, true);
    schedulePositionUpdate();

    return () => {
      document.removeEventListener("mousedown", handlePointerDown);
      window.removeEventListener("resize", schedulePositionUpdate);
      window.removeEventListener("scroll", schedulePositionUpdate, true);
      if (frame !== null) window.cancelAnimationFrame(frame);
    };
  }, [closeResourceGroupMenu, resourceGroupMenuItems.length, resourceGroupMenuPath, resourceGroupMenuAnchorRef, resourceGroupMenuRef, updateResourceGroupMenuPosition]);

  return {
    resourceFolderGroups,
    resourceGroupMenuFolder,
    resourceGroupMenuItems,
    groupSearchQuery,
    setGroupSearchQuery,
    toggleResourceGroupCollapsed,
    openResourceGroupMenu,
    closeResourceGroupMenu,
    updateResourceGroupMenuPosition,
  };
}
