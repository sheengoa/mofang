import { RadialImageBanner, ResourceItemVisual } from "./ResourceItemVisual";
// 径向菜单窗口专属样式：随动态 import 的 root 分包，主窗口不加载。
import "../../styles/radial-menu.css";
import { useEffect, useRef, useState, useCallback, useMemo, type CSSProperties } from "react";
import { useTranslation } from "react-i18next";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { invoke } from "@tauri-apps/api/core";
import { Icons } from "../../components/Icons";
import { HighlightText } from "../../components/HighlightText";
import { useRadialPreview } from "./useRadialPreview";
import { useRadialPaste } from "./useRadialPaste";
import { useRadialDrag } from "./useRadialDrag";
import { buildCategoryOptions, buildRadialItems, filterRecordsByCategory, groupChipDragProps, radialLocalSearchQuery } from "./radialItems";
import RadialSearchBar from "./RadialSearchBar";
import QuickPasteBadge from "./QuickPasteBadge";
import ResourceGroupDropdown from "./ResourceGroupDropdown";
import { useRadialBootstrap } from "./useRadialBootstrap";
import { useRadialBackendSearch } from "./useRadialBackendSearch";
import { useRadialNumberPaste } from "./useRadialNumberPaste";
import { useRadialTabs } from "./useRadialTabs";
import { useRadialSelection } from "./useRadialSelection";
import { useRadialScrollAnchor } from "./useRadialScrollAnchor";
import { useRadialGroupMenu } from "./useRadialGroupMenu";
import { useClipboardStore, type ClipType } from "../../stores/clipboardStore";
import { usePhraseStore, ALL_PHRASES_GROUP_ID } from "../../stores/phraseStore";
import { useSettingsStore } from "../../stores/settingsStore";
import { shouldUseTerminalPasteForMouseTrigger } from "../../utils/pasteMode";
import {
  applyThemeAttribute,
  parseThemePreference,
  resolveTheme,
  type ThemePreference,
} from "../../utils/theme";
import { ContentPreviewPanel } from "../../components/ContentPreviewPanel";
import { FileMediaVisual } from "../../components/FileMediaPreview";
import { BackToTopButton } from "../../components/BackToTop";
import { useBackToTop } from "../../hooks/useBackToTop";
import { useHorizontalWheelScroll } from "../../hooks/useHorizontalWheelScroll";
import { useRecordLocale } from "../../hooks/useRecordLocale";
import { RADIAL_PREVIEW_WIDTH, type RadialPreviewDirection } from "../../domain/preview";
import RadialItemAction from "./RadialItemAction";
import RadialScheduleAction from "./RadialScheduleAction";
import SchedulePanel from "./SchedulePanel";
import { useRadialSchedule } from "./useRadialSchedule";
import { formatTime } from "../../utils/formatTime";
import type { ResourceFolder } from "../../types";
import { findResourceFolder, formatResourceFolderPath, isResourceFolderPath } from "../../domain/groups";
import { UsageCountBadge } from "../../components/UsageCountBadge";
import {
  NAV_TAB_ICONS,
  RADIAL_SEARCH_PLACEHOLDER_KEYS,
  RADIAL_TAB_KEYS,
  flog,
  loadPasteLeftClickSetting,
  type PendingNativeDrag,
  type RadialItem,
  type TabKey,
} from "./radialShared";

export default function RadialMenu() {
  const { t } = useTranslation();

  const [visible, setVisible] = useState(false);
  const [activeTab, setActiveTab] = useState<TabKey>("phrases");
  const [selectedItemId, setSelectedItemId] = useState<string | null>(null);
  const [selectedItemIds, setSelectedItemIds] = useState<string[]>([]);
  const [clipboardCategory, setClipboardCategory] = useState<ClipType>("all");
  const [resourceGroups, setResourceGroups] = useState<ResourceFolder[]>([]);
  const [resourceGroup, setResourceGroup] = useState<string | null>(null);
  const [resourceGroupMenuPath, setResourceGroupMenuPath] = useState<string | null>(null);
  const [resourceGroupMenuPosition, setResourceGroupMenuPosition] = useState<{
    left: number;
    top: number;
  } | null>(null);
  // 资源分组下拉的子分组折叠状态：菜单存活期内记忆。
  const [collapsedGroupPaths, setCollapsedGroupPaths] = useState<string[]>([]);
  const [phraseGroupId, setPhraseGroupId] = useState<string | null>(ALL_PHRASES_GROUP_ID);
  // 搜索关键词：三 tab 共用一个输入行，过滤在 buildRadialItems 出口收口；
  // 菜单收起（resetState）即清词——每次呼出是全新会话。
  const [searchQuery, setSearchQuery] = useState("");
  const searchInputRef = useRef<HTMLInputElement | null>(null);
  // 菜单收起动画播放中（后端已发出 radial-menu-hide，窗口尚未停泊）。
  const [menuClosing, setMenuClosing] = useState(false);
  const [dragSessionItemId, setDragSessionItemId] = useState<string | null>(null);
  const [draggingItemId, setDraggingItemId] = useState<string | null>(null);

  const visibleRef = useRef(false);
  // 最近一次已知的主题偏好（含 "system"）：系统深浅色变化时按它重解析。
  const themePrefRef = useRef<ThemePreference>("light");
  const selectedItemIdRef = useRef<string | null>(null);
  const selectedItemIdsRef = useRef<string[]>([]);
  const shiftSelectionPointerItemIdRef = useRef<string | null>(null);
  // Shift+按下已选条目：按下不立即取消（capture 层已就绪拖出整组选区的
  // 拖拽会话），松手未成拖拽的 click 才取消加选——此 ref 标记待取消条目。
  const shiftToggleItemIdRef = useRef<string | null>(null);
  const activeTabRef = useRef<TabKey>("phrases");
  const clipboardCategoryRef = useRef<ClipType>("all");
  const resourceGroupRef = useRef<string | null>(null);
  // 本次菜单会话内用户是否已手动切换过分组：防止打开菜单时的异步
  // 分组记忆恢复在返回后覆盖用户先一步的手动选择。
  const resourceGroupTouchedRef = useRef(false);
  // 同样用于「记住上次模式」恢复：打开菜单期间用户已手动切换 tab 时，
  // 异步返回的记忆 tab 不得覆盖用户选择。
  const tabTouchedRef = useRef(false);
  const resourceGroupMenuRef = useRef<HTMLDivElement>(null);
  const resourceGroupMenuAnchorRef = useRef<HTMLButtonElement>(null);
  const categoriesScrollRef = useRef<HTMLDivElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  // 列表滚动锚点：后台整窗替换 records 时（粘贴使用重排/资源增删/打开
  // 菜单刷新），WebKitGTK 无 scroll anchoring，停留位置会被顶走。随
  // 滚动持续记住「视口顶条目 + 偏移」，同视图内容更新后重新对位。
  const phraseGroupIdRef = useRef<string | null>(ALL_PHRASES_GROUP_ID);
  const blurHideTimerRef = useRef<number | null>(null);
  const dragActiveRef = useRef(false);
  const shiftClickSelectionModeRef = useRef(false);
  const suppressClickRef = useRef(false);
  const nativeDragRef = useRef<PendingNativeDrag | null>(null);
  const dragSessionIdRef = useRef(0);
  const activeDragSessionIdRef = useRef<number | null>(null);
  const cancelledDragSessionsRef = useRef(new Set<number>());
  useEffect(() => { visibleRef.current = visible; }, [visible]);
  useEffect(() => { selectedItemIdRef.current = selectedItemId; }, [selectedItemId]);
  useEffect(() => { selectedItemIdsRef.current = selectedItemIds; }, [selectedItemIds]);
  useEffect(() => { activeTabRef.current = activeTab; }, [activeTab]);
  useEffect(() => { clipboardCategoryRef.current = clipboardCategory; }, [clipboardCategory]);
  useEffect(() => { resourceGroupRef.current = resourceGroup; }, [resourceGroup]);
  useEffect(() => { phraseGroupIdRef.current = phraseGroupId; }, [phraseGroupId]);


  const loadResourceGroups = useCallback(async () => {
    try {
      const groups = await invoke<ResourceFolder[]>("list_resource_groups");
      setResourceGroups(groups);
    } catch (error) {
      console.error("Failed to load radial resource groups:", error);
    }
  }, []);

  // 快捷输入数据在挂载时由 phraseStore.init() 预取（默认「全部」视图）；
  // 每次切到该 tab / 打开菜单时由 activateTab 重新加载，保证使用记录新鲜。

  useHorizontalWheelScroll(categoriesScrollRef, activeTab);

  // 资源分组下拉（折叠展平/定位/外点关闭）收口于 useRadialGroupMenu。
  const { resourceFolderGroups, resourceGroupMenuFolder, resourceGroupMenuItems, groupSearchQuery, setGroupSearchQuery, toggleResourceGroupCollapsed, openResourceGroupMenu, closeResourceGroupMenu } = useRadialGroupMenu({
    resourceGroups,
    resourceGroupMenuPath,
    collapsedGroupPaths,
    setCollapsedGroupPaths,
    setResourceGroupMenuPath,
    setResourceGroupMenuPosition,
    resourceGroupMenuRef,
    resourceGroupMenuAnchorRef,
  });

  // 预览子系统（展开/收起动画、分段加载与缓存、输入区扩放）收口于
  // useRadialPreview；拖拽会话 ref 注入使预览为拖拽让路。
  const {
    preview,
    previewClosing,
    previewSide,
    setPreviewSide,
    previewSideRef,
    previewWidthRef,
    previewCacheRef,
    previewRef,
    collapsePreview,
    dismissPreviewForDrag,
    togglePreview,
    handlePreviewLeave,
  } = useRadialPreview({ dragActiveRef, nativeDragRef });

  const cancelPendingNativeDrag = useCallback((pending: PendingNativeDrag | null) => {
    if (!pending || !pending.armRequested || pending.nativeStarted) return;
    cancelledDragSessionsRef.current.add(pending.sessionId);
    const cancelTask = invoke("cancel_radial_file_drag", {
      sessionId: pending.sessionId,
    });
    if (pending.armCompleted) {
      void cancelTask.then(
        () => cancelledDragSessionsRef.current.delete(pending.sessionId),
        () => cancelledDragSessionsRef.current.delete(pending.sessionId),
      );
    }
    else void cancelTask.catch(() => {});
  }, [cancelledDragSessionsRef]);


  // 启动预载与缩放收口于 useRadialBootstrap（show/scale 事件继续消费 applyUiScale）。
  const { applyUiScale } = useRadialBootstrap({ themePrefRef, loadResourceGroups, activeTabRef, resourceGroupRef });

  // tab/分类/分组切换与跨重启记忆收口于 useRadialTabs。
  const {
    applyResourceGroupSwitch,
    restoreResourceGroup,
    restoreLastTab,
    handleTabClick,
    handleCategoryClick,
  } = useRadialTabs({
    collapsePreview,
    closeResourceGroupMenu,
    loadResourceGroups,
    setActiveTab,
    activeTabRef,
    setClipboardCategory,
    clipboardCategoryRef,
    setResourceGroup,
    resourceGroupRef,
    resourceGroupTouchedRef,
    tabTouchedRef,
    setSelectedItemId,
    selectedItemIdRef,
    setSelectedItemIds,
    selectedItemIdsRef,
    shiftSelectionPointerItemIdRef,
    shiftToggleItemIdRef,
    shiftClickSelectionModeRef,
    setPhraseGroupId,
    phraseGroupIdRef,
  });


  const resetState = useCallback((preserveClickSuppression = false) => {
    cancelPendingNativeDrag(nativeDragRef.current);
    collapsePreview(false);
    closeResourceGroupMenu();
    dragActiveRef.current = false;
    if (!preserveClickSuppression) suppressClickRef.current = false;
    visibleRef.current = false;
    setVisible(false);
    setSelectedItemId(null);
    selectedItemIdRef.current = null;
    setSelectedItemIds([]);
    selectedItemIdsRef.current = [];
    shiftSelectionPointerItemIdRef.current = null;
    shiftToggleItemIdRef.current = null;
    shiftClickSelectionModeRef.current = false;
    setSearchQuery("");
    // 后端过滤词一并清零：剪藏/资源 tab 的搜索已透传 store
    // （useRadialBackendSearch），下次呼出 show 处理器的 loadRecords
    // 必须是无过滤全量。
    useClipboardStore.getState().setSearch("");
    setDragSessionItemId(null);
    setDraggingItemId(null);
    nativeDragRef.current = null;
    activeDragSessionIdRef.current = null;
  }, [cancelPendingNativeDrag, closeResourceGroupMenu, collapsePreview]);

  // 拖拽子系统（武装/阈值/原生启动/收尾与 pointer 装配）收口于 useRadialDrag。
  const {
    finishPendingPointerDrag,
    handleRadialDragStarted,
    handleRadialDragFinished,
  } = useRadialDrag({
    dragActiveRef,
    nativeDragRef,
    suppressClickRef,
    cancelledDragSessionsRef,
    activeDragSessionIdRef,
    dragSessionIdRef,
    visibleRef,
    setVisible,
    shiftClickSelectionModeRef,
    selectedItemIdsRef,
    setDragSessionItemId,
    setDraggingItemId,
    resetState,
    cancelPendingNativeDrag,
    dismissPreviewForDrag,
    previewRef,
  });

  // 悬停定位与 Shift 加减选收口于 useRadialSelection。
  const { updateHoverFromPoint, selectItemWithShift, deselectItemWithShift } = useRadialSelection({
    dragActiveRef,
    nativeDragRef,
    shiftClickSelectionModeRef,
    selectedItemIdsRef,
    selectedItemIdRef,
    setSelectedItemId,
    setSelectedItemIds,
  });

  // 粘贴子系统（多条合并/整组粘贴/收藏切换）收口于 useRadialPaste。
  const { handleItemPaste, handlePasteGroup, toggleRecordPinned } = useRadialPaste({
    resetState,
    resourceGroupRef,
  });

  // 定时粘贴子系统（面板开合/payload 快照/任务创建）收口于 useRadialSchedule；
  // resetState 定义在后（TDZ），经 ref 注入。
  const resetStateRef = useRef<() => void>(() => {});
  const { handleScheduleClick, closeSchedulePanel, schedulePanelProps } = useRadialSchedule({
    resetStateRef,
    menuVisible: visible,
  });
  // ref 同步走 effect（渲染期禁改 ref，react-hooks/refs）
  useEffect(() => {
    resetStateRef.current = resetState;
  }, [resetState]);

  // Popup 点击：点在菜单内空白（非按钮/非交互元素）时不再收起菜单，
  // 仅收起预览、关闭分组下拉与定时面板并清除选中。菜单收起只由点击
  // 窗口外部（后端失焦回收）或再次触发快捷键完成。
  const handlePopupClick = useCallback(() => {
    collapsePreview();
    closeResourceGroupMenu();
    closeSchedulePanel();
    setSelectedItemId(null);
    selectedItemIdRef.current = null;
    setSelectedItemIds([]);
    selectedItemIdsRef.current = [];
    shiftToggleItemIdRef.current = null;
    shiftClickSelectionModeRef.current = false;
  }, [collapsePreview, closeResourceGroupMenu, closeSchedulePanel]);
  useEffect(() => {
    let unlisteners: UnlistenFn[] = [];
    let disposed = false;

    const setup = async () => {
      // 快捷键的 X11 全局 grab 会先抢走焦点（DOM blur），后端的快捷键
      // 处理器随后才运行——若 blur 立即自隐藏，处理器会误判"窗口未显示"
      // 而重新弹出，二次按键永远无法收起。因此自隐藏延迟一拍，期间收到
      // 后端 hide/show 事件或焦点回归（用户点了回来）即取消。
      const cancelPendingBlurHide = () => {
        if (blurHideTimerRef.current !== null) {
          window.clearTimeout(blurHideTimerRef.current);
          blurHideTimerRef.current = null;
        }
      };
      // 诊断：径向窗口焦点丢失往往先于用户感知的"菜单消失"。
      void getCurrentWindow().onFocusChanged(({ payload: focused }) => {
        flog(`radial window focus changed: focused=${focused}`);
        if (focused) cancelPendingBlurHide();
      });

      // Listen for radial-menu-show event from backend (keyboard shortcut triggered)
      const [unShow, unHide, unDragStarted, unDragFinished, unScaleChanged] = await Promise.all([
        listen<{ theme: string; scale?: number; previewSide?: RadialPreviewDirection; previewWidth?: number }>("radial-menu-show", (e) => {
          cancelPendingBlurHide();
          // 后端会先显示窗口再发事件，必须先同步开放前端交互，避免首次按下落在隐藏状态。
          if (typeof e.payload.scale === "number") applyUiScale(e.payload.scale);
          // 打开时已按该方向/宽度预留好扩展条带（几何不再变化），此处仅同步。
          const side = e.payload.previewSide === "left" ? "left" : "right";
          previewSideRef.current = side;
          setPreviewSide(side);
          previewWidthRef.current = typeof e.payload.previewWidth === "number" ? Math.max(0, Math.floor(e.payload.previewWidth)) : RADIAL_PREVIEW_WIDTH;
          const pending = nativeDragRef.current;
          if (pending && !pending.nativeStarted) {
            cancelPendingNativeDrag(pending);
            nativeDragRef.current = null;
            dragActiveRef.current = false;
            activeDragSessionIdRef.current = null;
          }
          visibleRef.current = true;
          setVisible(true);
          if (!dragActiveRef.current && !nativeDragRef.current) {
            collapsePreview();
            previewCacheRef.current.clear();
            suppressClickRef.current = false;
            setDragSessionItemId(null);
            setDraggingItemId(null);
          }
          themePrefRef.current = parseThemePreference(e.payload.theme);
          applyThemeAttribute(resolveTheme(themePrefRef.current));
          void loadPasteLeftClickSetting();
          setSelectedItemId(null);
          selectedItemIdRef.current = null;
          setSelectedItemIds([]);
          selectedItemIdsRef.current = [];
          shiftSelectionPointerItemIdRef.current = null;
          shiftClickSelectionModeRef.current = false;
          // 防御重置（同选择态口径）：兜住未经理 hide 的重复 show，呼出即空搜索；
          // store 侧过滤词同步清零，随后的 loadRecords 即无过滤全量。
          setSearchQuery("");
          useClipboardStore.getState().setSearch("");
          // 每次打开菜单恢复「记住的上次模式」：手动切 tab 时已持久化，
          // 无记忆（首次使用）时保持初始「最近」；异步返回前用户已手动
          // 切换 tab 时以用户选择为准。
          tabTouchedRef.current = false;
          closeResourceGroupMenu();
          // 资源分组浏览位置保留记忆：本次运行内沿用内存值，跨重启由设置恢复。
          // 每次打开菜单先重置"用户已手动切换分组"标记，再恢复记忆值；
          // 恢复期间用户的手动切换不会被异步返回的记忆值覆盖。
          resourceGroupTouchedRef.current = false;
          void restoreResourceGroup();
          void restoreLastTab();
          // 打开即聚焦搜索框：呼出菜单直接打字即搜（启动器式零点击入口）。
          window.setTimeout(() => searchInputRef.current?.focus(), 0);
          // Refresh data
          useClipboardStore.getState().setCategory("all");
          useClipboardStore.getState().loadRecords(false, "all");
          usePhraseStore.getState().loadGroups();
        }),
        listen("radial-menu-hide", () => {
          cancelPendingBlurHide();
          // 后端约 170ms 后原地停泊（清输入区、归还焦点，不 unmap——
          // 窗管的偏心退场动画永不出现），期间播放居中缩小退场动画。
          setMenuClosing(true);
          window.setTimeout(() => setMenuClosing(false), 150);
          // 原生窗口已被后端隐藏，下次显示会重新定位并重置输入区域。
          resetState();
        }),
        listen("radial-drag-started", handleRadialDragStarted),
        listen("radial-drag-finished", handleRadialDragFinished),
        listen<{ scale: number }>("radial-scale-changed", (e) => {
          applyUiScale(e.payload.scale);
        }),
      ]);
      if (disposed) {
        [unShow, unHide, unDragStarted, unDragFinished, unScaleChanged].forEach((fn) => fn());
        return;
      }
      unlisteners = [unShow, unHide, unDragStarted, unDragFinished, unScaleChanged];
    };

    void setup().catch((error) => {
      if (!disposed) console.error("Failed to register radial menu listeners:", error);
    });

    // Mouse move: update hover state from cursor position (only when visible)
    const handleMouseMove = (e: MouseEvent) => {
      if (visibleRef.current) updateHoverFromPoint(e.clientX, e.clientY);
    };

    // Keyboard: Escape to dismiss
    const handleKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && visibleRef.current) {
        resetState();
        // Linux 窗口常驻映射，前端不得直接 unmap（会触发窗管偏心退场
        // 动画）；走后端停泊，由后端归还焦点。
        void invoke("hide_radial_menu").catch(() => {});
      }
    };

    // Blur: dismiss when window loses focus
    const handleBlur = () => {
      const pending = nativeDragRef.current;
      if (
        visibleRef.current
        && pending
        && !pending.thresholdCrossed
        && !pending.nativeStarted
      ) {
        finishPendingPointerDrag(pending);
        resetState();
        void invoke("hide_radial_menu").catch(() => {});
        return;
      }
      // 系统截图会暂时抢走焦点；扩展预览仍由整个弹出窗口承载，不能因此关闭。
      // 真正移出窗口时由 onMouseLeave 收起预览，再沿用普通菜单的失焦隐藏逻辑。
      if (visibleRef.current && previewRef.current && !dragActiveRef.current && !nativeDragRef.current) {
        return;
      }
      if (visibleRef.current && !dragActiveRef.current && !nativeDragRef.current) {
        // 延迟自隐藏：给后端快捷键处理器留出竞态窗口（见
        // cancelPendingBlurHide 注释）。真实失焦（点击其他应用）时没有
        // 事件来取消，150ms 后照常隐藏。
        if (blurHideTimerRef.current !== null) {
          window.clearTimeout(blurHideTimerRef.current);
        }
        blurHideTimerRef.current = window.setTimeout(() => {
          blurHideTimerRef.current = null;
          if (
            visibleRef.current
            && !dragActiveRef.current
            && !nativeDragRef.current
          ) {
            resetState();
            void invoke("hide_radial_menu").catch(() => {});
          }
        }, 150);
      }
    };

    document.addEventListener("mousemove", handleMouseMove);
    document.addEventListener("keydown", handleKeyDown);
    window.addEventListener("blur", handleBlur);

    return () => {
      disposed = true;
      cancelPendingNativeDrag(nativeDragRef.current);
      if (blurHideTimerRef.current !== null) {
        window.clearTimeout(blurHideTimerRef.current);
        blurHideTimerRef.current = null;
      }
      unlisteners.forEach((fn) => fn());
      document.removeEventListener("mousemove", handleMouseMove);
      document.removeEventListener("keydown", handleKeyDown);
      window.removeEventListener("blur", handleBlur);
    };
  }, [
    applyUiScale,
    closeResourceGroupMenu,
    collapsePreview,
    cancelPendingNativeDrag,
    handleRadialDragFinished,
    handleRadialDragStarted,
    finishPendingPointerDrag,
    loadResourceGroups,
    resetState,
    restoreLastTab,
    restoreResourceGroup,
    updateHoverFromPoint,
    previewCacheRef,
    previewRef,
    previewSideRef,
    previewWidthRef,
    setPreviewSide,
  ]);

  const records = useClipboardStore((s) => s.records);
  const phraseGroups = usePhraseStore((s) => s.groups);
  const phrases = usePhraseStore((s) => s.phrases);
  const pasteLeftClick = useSettingsStore((s) => s.pasteLeftClick);
  const countSortOn = useSettingsStore((s) => s.contentSort === "count");
  const recordLocale = useRecordLocale();

  // hover 每次移动都会触发整树重渲：过滤与条目映射（最多 2000 条、含
  // 日期解析）必须 memo，不能落在渲染体裸代码里。类别过滤走 domain 唯一
  // 判定（含收藏语义）——曾因本处内联副本漏掉 favorites，收藏上线时
  // 径向菜单成了「A 界面有、B 界面没有」的盲区。映射实现在 radialItems.ts
  // （纯函数模块），此处只保留 useMemo 缓存壳。
  const filteredRecords = useMemo(
    () => filterRecordsByCategory(records, clipboardCategory),
    [records, clipboardCategory],
  );

  const items: RadialItem[] = useMemo(
    () => buildRadialItems({
      activeTab,
      records,
      filteredRecords,
      resourceGroup,
      phrases,
      phraseGroupId,
      recordLocale,
      // 剪藏/资源 tab 的结果集已由后端按搜索词过滤（useRadialBackendSearch
      // 透传），本地不再二次过滤——仅文件正文命中的条目预览字段不含关键词，
      // 本地过滤会误删；本地关键词过滤只服务快捷输入短语。
      searchQuery: radialLocalSearchQuery(activeTab, searchQuery),
      t,
    }),
    [activeTab, filteredRecords, records, resourceGroup, phrases, phraseGroupId, recordLocale, searchQuery, t],
  );

  // 统一的「回到顶部」：tab / 分类 / 分组 / 内容变化后重新评估按钮可见性。
  const backToTop = useBackToTop({
    resetKey: `${activeTab}|${clipboardCategory}|${phraseGroupId}|${resourceGroup ?? ""}|${items.length}`,
  });

  // ── 滚动停留位置保持（滚动锚点）──
  // 视图标识不含 items.length：内容多寡变化恰恰是需要恢复对位的场景，
  // 只有 tab/类别/分组本身切换（视图换内容）才放弃旧锚点；搜索词变化
  // 同属「视图换内容」（结果集收窄），一并放弃旧锚点回到顶部。
  const listViewKey = `${activeTab}|${clipboardCategory}|${phraseGroupId}|${resourceGroup ?? ""}|${searchQuery.trim()}`;

  // 滚动锚点收口于 useRadialScrollAnchor（items 变化重对位 + 滚动刷新 +
  // 换视图冻结等待新内容）；contentIds 供其判定新视图内容已落地。
  const scrollContentIds = useMemo(() => [records, phrases], [records, phrases]);
  useRadialScrollAnchor(listRef, listViewKey, items, scrollContentIds);

  // 搜索会话（剪藏/资源词透传后端防抖加载 + Enter 粘贴首条命中）收口于
  // useRadialBackendSearch；呼出/收起清后端过滤词在 show/resetState 两侧。
  const { handleSearchEnter } = useRadialBackendSearch({
    activeTab,
    searchQuery,
    resourceGroupRef,
    visibleRef,
    items,
    handleItemPaste,
    pasteLeftClick,
  });

  // 数字键速贴（呼出 → 按 1-9 直贴第 N 条，拦截口径见 hook 头注释）收口于 useRadialNumberPaste。
  useRadialNumberPaste({ visibleRef, searchInputRef, searchQuery, items, handleItemPaste, pasteLeftClick });

  // chips 选项与分组拖拽属性构建收口于 radialItems（纯函数模块）。
  const categories = buildCategoryOptions(activeTab, phraseGroups, t);

  const activeCategory = activeTab === "clipboard" ? clipboardCategory : phraseGroupId;
  const getResourceGroupControlLabel = (group: ResourceFolder) => (
    resourceGroup && isResourceFolderPath(resourceGroup, group.path)
      ? formatResourceFolderPath(resourceGroup)
      : group.name
  );

  // groupPath 是单击切换的目标（chip 对应的顶层分组），pastePath 是 Shift+单击
  // 粘贴的目标分组，浏览子分组时两者可能不同。
  const handleGroupChipClick = (
    groupPath: string,
    pastePath: string,
    groupCount: number,
    shiftKey: boolean,
  ) => {
    if (shiftKey && groupCount > 0 && pasteLeftClick !== "terminal") {
      void handlePasteGroup(pastePath);
      return;
    }
    applyResourceGroupSwitch(groupPath);
  };

  // 分组下拉渲染收口在 ResourceGroupDropdown（portal 模式同 SchedulePanel）。
  const resourceGroupMenu = resourceGroupMenuPath && resourceGroupMenuFolder
    ? (
      <ResourceGroupDropdown
        panelRef={resourceGroupMenuRef}
        position={resourceGroupMenuPosition}
        items={resourceGroupMenuItems}
        collapsedPaths={collapsedGroupPaths}
        searchQuery={groupSearchQuery}
        onSearchChange={setGroupSearchQuery}
        activePath={resourceGroup}
        onToggleCollapsed={toggleResourceGroupCollapsed}
        onSwitch={applyResourceGroupSwitch}
      />
    )
    : null;

  return (
    <div className={`radial-menu-overlay${visible ? "" : " radial-menu-hidden"}`}>
      <div
        className={`radial-menu-popup ${previewSide === "left" ? "strip-left" : "strip-right"}${preview ? " preview-open" : ""}${dragSessionItemId ? " drag-session" : ""}${visible ? " radial-menu-appearing" : ""}${menuClosing ? " radial-menu-closing" : ""}`}
        style={preview ? {
          "--radial-preview-width": `${preview.layout.width}px`,
        } as CSSProperties : undefined}
        onClick={handlePopupClick}
        onMouseLeave={handlePreviewLeave}
      >
        <div className="radial-menu-main">
          <div className="radial-menu-nav">
          {RADIAL_TAB_KEYS.map((tab) => (
            <button
              key={tab}
              className={`radial-menu-nav-tab ${activeTab === tab ? "active" : ""}`}
              data-radial-nav={tab}
              aria-label={t(`tabs.${tab}`)}
              title={t(`tabs.${tab}`)}
              onClick={(e) => handleTabClick(e, tab)}
            >
              {NAV_TAB_ICONS[tab]}
            </button>
          ))}
          </div>

          <RadialSearchBar
            value={searchQuery}
            inputRef={searchInputRef}
            placeholder={t(RADIAL_SEARCH_PLACEHOLDER_KEYS[activeTab])}
            onChange={(value) => { setSearchQuery(value); collapsePreview(); }}
            onClear={() => setSearchQuery("")}
            onEnter={handleSearchEnter}
          />

          {activeTab === "resources" ? (
            <div
              ref={categoriesScrollRef}
              className="radial-menu-categories radial-menu-resource-groups"
              data-radial-categories
            >
              <button
                type="button"
                className={`radial-menu-category-chip ${resourceGroup === null ? "active" : ""}`}
                data-radial-category="all-resources"
                onClick={(e) => {
                  e.preventDefault();
                  e.stopPropagation();
                  applyResourceGroupSwitch(null);
                }}
              >
                {t("resources.allGroups")}
              </button>
              {(() => {
                const ungroupedCount = resourceGroups.find((group) => group.name === "")?.count ?? 0;
                return (
                  <button
                    type="button"
                    className={`radial-menu-category-chip ${resourceGroup === "" ? "active" : ""}`}
                    data-radial-category="ungrouped-resources"
                    {...groupChipDragProps("", ungroupedCount)}
                    onClick={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      handleGroupChipClick("", "", ungroupedCount, e.shiftKey);
                    }}
                  >
                    {t("resources.ungrouped")}
                  </button>
                );
              })()}
              {resourceFolderGroups.map((group) => {
                const hasChildren = (group.children ?? []).length > 0;
                const isActive = resourceGroup !== null
                  && isResourceFolderPath(resourceGroup, group.path);
                const groupLabel = getResourceGroupControlLabel(group);
                // 标签显示当前浏览路径时，粘贴/拖出与空组判断同样只作用于该路径；
                // 子树中查不到（数据不一致）时 count 视为 0，安全退化为普通切换。
                const pastePath = isActive && resourceGroup !== null ? resourceGroup : group.path;
                const pasteCount = pastePath === group.path
                  ? group.count
                  : findResourceFolder(group.children ?? [], pastePath)?.count ?? 0;
                const dragProps = groupChipDragProps(pastePath, pasteCount);
                const handleChipClick = (e: React.MouseEvent) => {
                  e.preventDefault();
                  e.stopPropagation();
                  handleGroupChipClick(group.path, pastePath, pasteCount, e.shiftKey);
                };
                return hasChildren ? (
                  <div
                    key={group.path}
                    className={`radial-menu-resource-group-control${isActive ? " active" : ""}${resourceGroupMenuPath === group.path ? " open" : ""}`}
                  >
                    <button
                      type="button"
                      className="radial-menu-resource-group-main"
                      {...dragProps}
                      onClick={handleChipClick}
                      title={groupLabel}
                    >
                      <span>{groupLabel}</span>
                    </button>
                    <button
                      type="button"
                      className="radial-menu-resource-group-chevron"
                      ref={(element) => {
                        if (resourceGroupMenuPath === group.path) {
                          resourceGroupMenuAnchorRef.current = element;
                        }
                      }}
                      onClick={(e) => {
                        e.preventDefault();
                        e.stopPropagation();
                        if (resourceGroupMenuPath === group.path) {
                          closeResourceGroupMenu();
                          return;
                        }
                        // 打开即播种默认全折叠 + 清词（收口 useRadialGroupMenu）。
                        openResourceGroupMenu(group, e.currentTarget);
                      }}
                      aria-label={t("resources.openSubfolders")}
                      aria-expanded={resourceGroupMenuPath === group.path}
                      aria-haspopup="menu"
                      title={t("resources.openSubfolders")}
                    >
                      {Icons.chevronDown}
                    </button>
                  </div>
                ) : (
                  <button
                    key={group.path}
                    type="button"
                    className={`radial-menu-category-chip ${isActive ? "active" : ""}`}
                    {...dragProps}
                    onClick={handleChipClick}
                    title={group.name}
                  >
                    {group.name}
                  </button>
                );
              })}
            </div>
          ) : categories.length > 0 && (
            <div
              ref={categoriesScrollRef}
              className="radial-menu-categories"
              data-radial-categories
            >
              {categories.map((cat) => (
                <button
                  key={cat.key}
                  className={`radial-menu-category-chip ${activeCategory === cat.key ? "active" : ""}`}
                  data-radial-category={cat.key}
                  onClick={(e) => handleCategoryClick(e, cat.key)}
                >
                  {cat.label}
                </button>
              ))}
            </div>
          )}

          <div
            ref={(element) => {
              listRef.current = element;
              backToTop.containerRef(element);
            }}
            className={`radial-menu-list${searchQuery ? " searching" : ""}`}
            data-radial-list
          >
            {items.length === 0 ? (
              <div className="radial-menu-empty">{t("radialMenu.empty")}</div>
            ) : (
              items.map((item, index) => (
                <div
                  key={item.id}
                  className={`radial-menu-item${selectedItemId === item.id || selectedItemIds.includes(item.id) ? " selected" : ""}${draggingItemId === item.id ? " dragging" : ""}${item.sourceLabel ? " has-source" : ""}${countSortOn && item.useCount != null ? " has-count" : ""}`}
                  data-radial-item-id={item.id}
                  data-radial-drag-kind={item.dragKind}
                  data-radial-drag-source={item.dragSource}
                  data-radial-drag-path={item.dragPath}
                  onPointerDown={(e) => {
                    if (!e.shiftKey || e.button !== 0) return;
                    e.preventDefault();
                    e.stopPropagation();
                    shiftSelectionPointerItemIdRef.current = item.id;
                    // 已选条目：按下不立即取消——按住可拖出整组选区
                    // （capture 层已就绪拖拽会话），松手未成拖拽的
                    // click 再取消加选；未选条目按一下即加选。
                    if (selectedItemIdsRef.current.includes(item.id)) {
                      shiftToggleItemIdRef.current = item.id;
                      return;
                    }
                    selectItemWithShift(item.id);
                  }}
                  onPointerUp={() => {
                    if (shiftSelectionPointerItemIdRef.current !== item.id) return;
                    window.setTimeout(() => {
                      if (shiftSelectionPointerItemIdRef.current === item.id) {
                        shiftSelectionPointerItemIdRef.current = null;
                      }
                      if (shiftToggleItemIdRef.current === item.id) {
                        shiftToggleItemIdRef.current = null;
                      }
                    }, 0);
                  }}
                  onClick={(e) => {
                    e.stopPropagation();
                    if (shiftSelectionPointerItemIdRef.current === item.id) {
                      shiftSelectionPointerItemIdRef.current = null;
                      if (shiftToggleItemIdRef.current === item.id) {
                        shiftToggleItemIdRef.current = null;
                        if (suppressClickRef.current) {
                          // 拖拽已真实发生：幽灵 click 只消费抑制标记，不改选区。
                          suppressClickRef.current = false;
                        } else if (e.shiftKey) {
                          e.preventDefault();
                          deselectItemWithShift(item.id);
                        }
                      }
                      return;
                    }
                    if (suppressClickRef.current) {
                      suppressClickRef.current = false;
                      return;
                    }
                    if (e.shiftKey) {
                      e.preventDefault();
                      if (selectedItemIdsRef.current.includes(item.id)) {
                        deselectItemWithShift(item.id);
                      } else {
                        selectItemWithShift(item.id);
                      }
                      return;
                    }
                    const itemIds = shiftClickSelectionModeRef.current
                      && selectedItemIdsRef.current.length > 0
                      ? selectedItemIdsRef.current
                      : [item.id];
                    handleItemPaste(
                      itemIds,
                      shouldUseTerminalPasteForMouseTrigger(pasteLeftClick, "left"),
                    );
                  }}
                  onContextMenu={(e) => {
                    e.preventDefault();
                    e.stopPropagation();
                    handleItemPaste(
                      item.id,
                      shouldUseTerminalPasteForMouseTrigger(pasteLeftClick, "right"),
                    );
                  }}
                >
                    <div className="radial-menu-item-content">
                    {item.isResource ? (
                      <ResourceItemVisual item={item} search={searchQuery} />
                    ) : item.type === "image" ? (
                      <RadialImageBanner recordId={item.id} />
                    ) : item.imagePath ? (
                      <FileMediaVisual path={item.imagePath} className="radial-menu-file-media" />
                    ) : item.filePath && item.fileMediaKind ? (
                      <FileMediaVisual
                        path={item.filePath}
                        className="radial-menu-file-media"
                      />
                    ) : (
                      <span className="radial-menu-item-text">
                        <HighlightText
                          text={item.content.length > 300
                            ? item.content.slice(0, 300) + "…"
                            : item.content}
                          search={searchQuery}
                        />
                      </span>
                    )}
                  </div>
                  {(index < 9 || (item.isResource
                    ? (item.resourceTitle || item.createdAt || item.usedAtLabel || item.useCount != null || item.previewAvailable)
                    : (item.createdAt || item.usedAtLabel || item.useCount != null || item.title || item.previewAvailable || item.pinned !== undefined))) && (
                    <div className="radial-menu-item-footer">
                      <div className="radial-menu-item-meta">
                        {item.isResource && item.resourceTitle && (
                          <strong className="radial-menu-resource-title">
                            <HighlightText text={item.resourceTitle} search={searchQuery} />
                          </strong>
                        )}
                        {(index < 9 || item.usedAtLabel || item.createdAt) && (
                          <span className="radial-menu-item-time-row">
                            {index < 9 && <QuickPasteBadge n={index + 1} />}
                            <span className="radial-menu-item-time">{item.usedAtLabel ?? (item.createdAt ? formatTime(item.createdAt) : "")}</span>
                          </span>
                        )}
                        {countSortOn && item.useCount != null && (
                          <UsageCountBadge count={item.useCount} />
                        )}
                        {!item.isResource && item.title && (
                          <span className="radial-menu-item-remark">
                            <HighlightText text={item.title} search={searchQuery} />
                          </span>
                        )}
                        {item.sourceLabel && (
                          <span
                            className="radial-menu-item-source"
                            title={item.sourceLabel}
                          >
                            {item.sourceLabel}
                          </span>
                        )}
                      </div>
                      {/* 动作区对全部条目开放：收藏钮仅剪藏条目、预览钮按
                          previewAvailable、定时钮全量（规则 17 收口不变）。 */}
                      <div className="radial-menu-item-actions">
                        {!item.isResource && item.pinned !== undefined && (
                          <RadialItemAction
                            className={`radial-menu-item-pin${item.pinned ? " pinned" : ""}`}
                            data-radial-item-pin
                            aria-pressed={item.pinned}
                            aria-label={t(item.pinned ? "common.unfavorite" : "common.favorite")}
                            title={t(item.pinned ? "common.unfavorite" : "common.favorite")}
                            onClick={() => toggleRecordPinned(item.id, Boolean(item.pinned))}
                          >
                            {Icons.star}
                          </RadialItemAction>
                        )}
                        <RadialScheduleAction
                          aria-label={t("scheduledPaste.scheduleAction")}
                          title={t("scheduledPaste.scheduleAction")}
                          onClick={(event) => handleScheduleClick(item, event.currentTarget.getBoundingClientRect())}
                        />
                        <RadialItemAction
                          className="radial-menu-preview-trigger"
                          data-radial-preview-trigger
                          aria-expanded={preview?.itemId === item.id}
                          aria-label={t(
                            preview?.itemId === item.id
                              ? "radialMenu.closePreview"
                              : "radialMenu.openPreview",
                          )}
                          title={t(
                            preview?.itemId === item.id
                              ? "radialMenu.closePreview"
                              : "radialMenu.openPreview",
                          )}
                          onClick={() => {
                            suppressClickRef.current = false;
                            togglePreview(item);
                          }}
                        >
                          {preview?.itemId === item.id ? Icons.collapse : Icons.expand}
                        </RadialItemAction>
                      </div>
                    </div>
                  )}
                </div>
              ))
            )}
          </div>

          <BackToTopButton
            visible={backToTop.visible}
            onTop={backToTop.scrollToTop}
            label={t("common.backToTop")}
          />
        </div>

        {preview && (
          <ContentPreviewPanel
            className={`radial-menu-preview${previewClosing ? " preview-closing" : ""}`}
            segments={preview.segments}
            onClose={() => collapsePreview()}
            onClick={(e) => e.stopPropagation()}
          />
        )}
      </div>
      {schedulePanelProps && <SchedulePanel {...schedulePanelProps} />}
      {resourceGroupMenu}
    </div>
  );
}
