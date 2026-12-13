import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { ConfirmDialog } from "../../components/ConfirmDialog";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "react-i18next";
import { useResourceStore } from "../../stores/clipboardStore";
import { useProjectStore } from "../../stores/projectStore";
import { useShallow } from "zustand/react/shallow";
import { useSettingsStore } from "../../stores/settingsStore";
import { useMultiSelect } from "../../hooks/useMultiSelect";
import { useCardColumns } from "../../hooks/useCardColumns";
import BatchSelectionBar from "../../components/BatchSelectionBar";
import { useBackToTop } from "../../hooks/useBackToTop";
import ResourceDetailPage from "./detail/ResourceDetailPage";
import { LibrarySettingsPopover } from "./fileView/LibrarySettingsPopover";
import { useResourceGroupSync } from "./fileView/useResourceGroupSync";
import { useResourceDetail } from "./detail/useResourceDetail";
import { useResourceMissingTrace } from "./fileView/useResourceMissingTrace";
import { useResourceDupes } from "./fileView/useResourceDupes";
import { useResourceGroupAdmin } from "./fileView/useResourceGroupAdmin";
import { useResourceBatchSelection } from "./fileView/useResourceBatchSelection";
import { ResourceGroupDialogs } from "./fileView/ResourceGroupDialogs";
import { useResourceMove } from "./fileView/useResourceMove";
import ResourceGroupChips from "./fileView/ResourceGroupChips";
import { PHONE_UPLOAD_GROUP, usePhoneUpload } from "./fileView/usePhoneUpload";
import { TrashPanel } from "./fileView/TrashPanel";
import { ResourceTagDialog } from "./fileView/ResourceTagDialog";
import { useResourceTagFilter } from "./fileView/useResourceTagFilter";
import { RESOURCE_MEDIA_KIND_LABEL_KEYS, type ResourceMediaKind } from "../../domain/mediaKind";
import { type ResourceTypeFilter } from "../../domain/mediaKind";
import { RESOURCE_COLUMN_MAX_EXPANDED } from "../../utils/cardGrid";
import { findResourceFolder, getResourceFolderRoot } from "../../domain/groups";
import type { ResourcePageTypeFilter } from "./fileView/resourceTypeFilters";
import { ResourceFilterRow } from "./fileView/ResourceFilterRow";
import { LibraryToolbar } from "./fileView/LibraryToolbar";
import { MissingActionBar } from "./fileView/MissingActionBar";
import { ResourceListView } from "./fileView/ResourceListView";
import { useResourceCardSize } from "./fileView/useResourceCardSize";
import { useLibrarySettingsPopover } from "./fileView/useLibrarySettingsPopover";
import { useBatchSelectionDeleteKey } from "./fileView/useBatchSelectionDeleteKey";
import { useProjectViewBridge } from "./fileView/useProjectViewBridge";
import { useResourceListModel } from "./fileView/useResourceListModel";
import ProjectView from "./projectView/ProjectView";
import ProjectViewSwitch from "./projectView/ProjectViewSwitch";
import ProjectSearchResults from "./projectView/ProjectSearchResults";

export default function ResourcePage() {
  const { t } = useTranslation();
  const {
    records,
    search,
    loading,
    loadedOnce,
    loadError,
    hasMore,
    init,
    setSearch,
    loadRecords,
    loadAllRecords,
    resourceGroup,
    setResourceGroup: setStoreResourceGroup,
    deleteRecord,
    deleteRecords,
  } = useResourceStore(
    useShallow((s) => ({
      records: s.records,
      search: s.search,
      loading: s.loading,
      loadedOnce: s.loadedOnce,
      loadError: s.loadError,
      hasMore: s.hasMore,
      init: s.init,
      setSearch: s.setSearch,
      loadRecords: s.loadRecords,
      loadAllRecords: s.loadAllRecords,
      resourceGroup: s.resourceGroup,
      setResourceGroup: s.setResourceGroup,
      deleteRecord: s.deleteRecord,
      deleteRecords: s.deleteRecords,
    })),
  );
  const contentSort = useSettingsStore((s) => s.contentSort);
  const resourceCardSize = useSettingsStore((s) => s.resourceCardSize);
  const setResourceCardSize = useSettingsStore((s) => s.setResourceCardSize);
  const { cardSize, handleCardSizeChange } = useResourceCardSize(resourceCardSize, setResourceCardSize);

  const [typeFilter, setTypeFilter] = useState<ResourcePageTypeFilter>("all");
  const resourceListRef = useRef<HTMLDivElement>(null);
  const [listElement, setListElement] = useState<HTMLDivElement | null>(null);
  const [feedback, setFeedback] = useState<"deleteFailed" | "deletedWithMissing" | "openFailed" | null>(null);
  // deletedWithMissing 消息的动态计数：文件在删除前就已不在磁盘、仅删除
  // 了记录的条目数（后端删除统计如实带回）。
  const [missingCount, setMissingCount] = useState(0);
  const feedbackTimerRef = useRef<number | null>(null);

  // 分组选中态以 store 为单一来源：store 字段同时驱动 record-updated 事件
  // 的过滤（recordMatchesCategory），页面只读写 store，不再维护本地副本。
  const [confirmState, setConfirmState] = useState<{
    message: string;
    hint?: string;
    onConfirm: () => void | Promise<void>;
  } | null>(null);
  // 回收站：入口角标随 resource-groups-changed 刷新（删除入站即触发）。
  const [trashOpen, setTrashOpen] = useState(false);
  // 工程视图与文件视图共用本页工具行与对话框，仅内容区切换。
  const projectView = useProjectStore((state) => state.view);
  const runProjectSearch = useProjectStore((state) => state.runProjectSearch);
  const searchResults = useProjectStore((state) => state.searchResults);
  const clearProjectSearch = useProjectStore((state) => state.runProjectSearch);
  const [trashCount, setTrashCount] = useState(0);

  const refreshTrashCount = useCallback(() => {
    invoke<number>("trash_items_count")
      .then((count) => setTrashCount(count))
      .catch((e) => console.error("Failed to count trash items:", e));
  }, []);

  useEffect(() => {
    refreshTrashCount();
  }, [refreshTrashCount]);

  const searchEffectInitializedRef = useRef(false);

  // kind→文案键映射收口在 domain/mediaKind.ts，本页只负责 t() 取值。
  const typeFilterLabel = useCallback(
    (kind: ResourceTypeFilter) => kind === "all" ? t("resources.typeAll") : t(RESOURCE_MEDIA_KIND_LABEL_KEYS[kind]),
    [t],
  );
  // 卡片回调保持引用稳定：ResourceCard 已 memo，内联箭头函数会让 memo 失效。
  const cardTypeLabel = useCallback(
    (kind: ResourceMediaKind) => t(RESOURCE_MEDIA_KIND_LABEL_KEYS[kind]),
    [t],
  );
  // 分组浏览的本地排序（最新/最旧）。「全部」视图按内容排序偏好展示，控件隐藏。
  const [sortOrderLocal, setSortOrderLocal] = useState<"newest" | "oldest">("newest");
  const sortOptions = useMemo(() => ([
    { value: "newest", label: t("resources.sortNewest") },
    { value: "oldest", label: t("resources.sortOldest") },
  ]), [t]);

  const showFeedback = useCallback((next: "deleteFailed" | "deletedWithMissing" | "openFailed") => {
    if (feedbackTimerRef.current !== null) window.clearTimeout(feedbackTimerRef.current);
    setFeedback(next);
    feedbackTimerRef.current = window.setTimeout(() => {
      setFeedback(null);
      feedbackTimerRef.current = null;
    }, 2200);
  }, []);

  useEffect(() => () => {
    if (feedbackTimerRef.current !== null) window.clearTimeout(feedbackTimerRef.current);
  }, []);

  // 详情子系统：详情记录状态与打开/关闭（history 联动）、滚动记忆恢复、
  // Esc 关闭、单条删除确认收口于 useResourceDetail；删除通道、确认框、
  // 反馈与列表滚动容器经参数注入。
  const {
    detailRecord,
    setDetailRecord,
    detailRecordId,
    closeDetail,
    openDetail,
    handleDeleteRecord,
  } = useResourceDetail({
    records,
    deleteRecord,
    setConfirmState,
    showFeedback,
    setMissingCount,
    resourceListRef,
    // 视图键：分组/筛选/搜索/排序任一变化即视为视图切换，条目锚点作废。
    scrollViewKey: [resourceGroup ?? "", typeFilter, search, sortOrderLocal].join("|"),
  });

  // 标签过滤子系统（目录/过滤态/批量打标对话框）收口于 useResourceTagFilter，
  // 在 useResourceDetail 之后调用（批量修补依赖 setDetailRecord）。
  const {
    resourceTag,
    tagFilterOptions,
    handleSelectTag,
    handleBatchTagsApplied,
    tagDialogIds,
    setTagDialogIds,
  } = useResourceTagFilter({ setDetailRecord });

  // 分组列表加载/库修订号对账/资源库路径子系统收口于 useResourceGroupSync；
  // 分组数据与库路径状态自持，浏览态（resourceGroup）与列表重载经参数注入。
  const {
    resourceGroups,
    setResourceGroups,
    resourceGroupsLoading,
    resourceGroupsError,
    setResourceGroupsError,
    loadResourceGroups,
    resourceLibraryPath,
    resourceLibraryPathLoading,
    resourceLibraryPathChanging,
    resourceLibraryPathError,
    handleChangeResourceLibraryPath,
  } = useResourceGroupSync({
    resourceGroup,
    loadRecords,
    refreshTrashCount,
    setStoreResourceGroup,
    resourceListRef,
  });

  useEffect(() => {
    setSearch("");
    setStoreResourceGroup(null);
    init("resources");
  }, [init, setSearch, setStoreResourceGroup]);

  useEffect(() => {
    if (!searchEffectInitializedRef.current) {
      searchEffectInitializedRef.current = true;
      return;
    }
    const timer = window.setTimeout(() => {
      void loadRecords(false, "resources", resourceGroup);
    }, 300);
    return () => window.clearTimeout(timer);
  }, [loadRecords, resourceGroup, search]);

  // 列数随列表宽度动态变化（最少两列）；卡片大小设置改变最小列宽槽位，
  // 紧凑档同宽容纳更多列。三页共用 hook，观察与钳制集中在其中；列表视图
  // 模型在下方按列数打包（高度感知最短列优先）。
  const columnCount = useCardColumns(listElement, cardSize, RESOURCE_COLUMN_MAX_EXPANDED);

  // 列表视图模型：类型/缺失过滤、分组本地排序、记录视图与分列收口于
  // useResourceListModel。
  const { filteredRecords, visibleIds, resourceViews, columns } = useResourceListModel({
    records,
    typeFilter,
    resourceGroup,
    sortOrderLocal,
    columnCount,
  });

  // 手机上传（工具栏按钮 + 二维码弹层 + 「手机上传」分组空态卡，见
  // usePhoneUpload）：弹层与库设置弹层同容器锚定，互斥展示。空态卡条件
  // 对齐下方空态分支（文件视图、选中该分组、无搜索/类型过滤、确实为空）。
  // 库设置弹层开合收口于 useLibrarySettingsPopover（下方调用，门控要读
  // 审查弹窗的挂起态）；两个子系统先于它初始化，经由 setter 前转器操作
  // 弹层——真实 setter 在 effect 里落到 ref。
  const resourceSettingsSetterRef = useRef<(open: boolean) => void>(() => {});
  const phoneUpload = usePhoneUpload({
    showEmptyCard: !trashOpen
      && projectView === "file"
      && resourceGroup === PHONE_UPLOAD_GROUP
      && !search.trim()
      && typeFilter === "all"
      && filteredRecords.length === 0,
    closeLibrarySettings: () => resourceSettingsSetterRef.current(false),
  });
  const {
    isSelecting,
    selectedIds,
    selectedCount,
    allVisibleSelected,
    startSelection,
    exitSelection,
    toggleSelected,
    isSelected,
    toggleAllVisible,
    selectIds,
  } = useMultiSelect(visibleIds);

  // 批量选择子系统：批量开关（请求序号竞态防护）/选中删除确认/批量态
  // 取消收口于 useResourceBatchSelection。
  const {
    selectingAll,
    deletingSelected,
    startResourceSelection,
    cancelResourceSelection,
    handleToggleAll,
    handleDeleteSelected,
  } = useResourceBatchSelection({
    isSelecting,
    allVisibleSelected,
    startSelection,
    exitSelection,
    selectIds,
    toggleAllVisible,
    selectedCount,
    selectedIds,
    typeFilter,
    resourceGroup,
    hasMore,
    loadAllRecords,
    deleteRecords,
    setConfirmState,
    setMissingCount,
    showFeedback,
  });

  // 缺失追溯与清理子系统：缺失计数/追溯对话框/清理确认/复查通知自持；
  // 记录列表、详情修补、删除通道、批量选择取消与反馈、库路径与设置
  // 入口经参数注入。
  const {
    missingAllCount,
    traceRecord,
    cleanupOpen,
    missingRecheckRunning,
    runMissingRecheck,
    openMissingCleanup,
    handleTraceCard,
    handleTraceDetail,
    traceDialogElement,
    cleanupDialogElement,
    missingNoticeElement,
  } = useResourceMissingTrace({
    records,
    setDetailRecord,
    deleteRecords,
    cancelResourceSelection,
    setMissingCount,
    showFeedback,
    resourceLibraryPath,
    setResourceSettingsOpen: (open: boolean) => resourceSettingsSetterRef.current(open),
  });

  // 重复图片审查子系统：入口在资源库设置面板内 → 先扫后确认对话框，组内
  // 删除走删除通道（进回收站）后重扫；入口元素由 hook 收口返回（1000 行守卫）。
  const {
    dupesOpen,
    dupesSettingsButtonElement,
    dupesDialogElement,
    dupesNoticeElement,
  } = useResourceDupes({
    deleteRecords,
    cancelResourceSelection,
  });

  // 库设置弹层开合（状态/按钮与弹层引用/外点与 Esc 门控）收口于
  // useLibrarySettingsPopover：审查弹窗打开期间挂起关闭（面板垫在弹窗
  // 遮罩下保持原位），打开前先收手机上传弹层（同容器互斥）。
  const {
    open: resourceSettingsOpen,
    setOpen: setResourceSettingsOpen,
    toggle: toggleResourceSettings,
    buttonRef: resourceSettingsButtonRef,
    popoverRef: resourceSettingsPopoverRef,
  } = useLibrarySettingsPopover({
    suspendClose: dupesOpen,
    closeSiblings: phoneUpload.closePhoneUpload,
  });
  useEffect(() => {
    resourceSettingsSetterRef.current = setResourceSettingsOpen;
  }, [setResourceSettingsOpen]);

  // 「缺失」筛选下的记录被追溯/清理/自动恢复清零后，chip 会消失，
  // 筛选状态跟着退回「全部」，避免停留在无提示的空视图。
  useEffect(() => {
    if (typeFilter === "missing" && !loading && missingAllCount === 0) {
      setTypeFilter("all");
    }
  }, [typeFilter, loading, missingAllCount]);

  // 移动子系统：移动入口（卡片/批量/详情）、对话框状态机、确认修补
  // 详情记录、成功反馈条与对话框 JSX 收口于 useResourceMove。
  const {
    moveDialog,
    openResourceMove,
    handleMoveCard,
    moveDialogElement,
    moveFeedbackElement,
  } = useResourceMove({
    filteredRecords,
    detailRecord,
    setDetailRecord,
    cancelResourceSelection,
    feedbackTimerRef,
    resourceGroups,
  });

  // 统一的「回到顶部」：批量选择模式下隐藏。
  const backToTop = useBackToTop({ enabled: !isSelecting });

  const handleSearchChange = useCallback((value: string) => {
    cancelResourceSelection();
    setSearch(value);
  }, [cancelResourceSelection, setSearch]);

  const handleSelectType = useCallback((next: ResourcePageTypeFilter) => {
    cancelResourceSelection();
    setTypeFilter(next);
  }, [cancelResourceSelection]);

  const resourceFolderGroups = useMemo(
    () => resourceGroups.filter((group) => group.name !== ""),
    [resourceGroups],
  );
  const selectedResourceFolder = useMemo(
    () => resourceGroup && resourceGroup !== ""
      ? findResourceFolder(resourceFolderGroups, resourceGroup)
      : null,
    [resourceFolderGroups, resourceGroup],
  );

  useEffect(() => {
    if (
      resourceGroup === null
      || resourceGroup === ""
      || resourceGroupsLoading
      || findResourceFolder(resourceFolderGroups, resourceGroup)
    ) {
      return;
    }
    setStoreResourceGroup(null);
    void loadRecords(false, "resources", null);
  }, [
    loadRecords,
    resourceFolderGroups,
    resourceGroup,
    resourceGroupsLoading,
    setStoreResourceGroup,
  ]);

  const handleSelectResourceGroup = useCallback((name: string | null) => {
    cancelResourceSelection();
    setStoreResourceGroup(name);
  }, [cancelResourceSelection, setStoreResourceGroup]);

  // 工程视图联动（搜索防抖 + 「在资源库中显示」定位）收口于 useProjectViewBridge。
  const locateRequest = useProjectStore((state) => state.locateRequest);
  useProjectViewBridge({
    projectView,
    search,
    setSearch,
    searchResultCount: searchResults.length,
    runProjectSearch,
    clearProjectSearch,
    onSelectResourceGroup: handleSelectResourceGroup,
    locateRequest,
  });

  // 分组管理子系统（对话框状态机/树形派生/CRUD/排序持久化）收口于
  // useResourceGroupAdmin；浏览态与加载通道由主组件注入。返回的 bundle
  // 原样交给 ResourceGroupDialogs（admin 与 hook 返回同型），页面只解构
  // 自身用到的三项——不必「解构 32 项再逐项拼回同一个对象」。
  const groupAdmin = useResourceGroupAdmin({
    resourceGroups,
    setResourceGroups,
    resourceGroup,
    setStoreResourceGroup,
    loadResourceGroups,
    loadRecords,
    setConfirmState,
    setResourceGroupsError,
  });
  const { resourceGroupManageOpen, openResourceGroupManage, handleReorderTopGroups } = groupAdmin;

  // 批量选择模式下按 Delete 键等同操作条删除按钮（复用同一确认流程）：
  // 生效条件折叠为 active——批量选择中、文件视图、详情页与任一对话框未打开。
  useBatchSelectionDeleteKey({
    active: isSelecting
      && selectedCount > 0
      && projectView === "file"
      && !trashOpen
      && !detailRecordId
      && !confirmState
      && !moveDialog
      && !cleanupOpen
      && !traceRecord
      && !resourceGroupManageOpen,
    onDelete: handleDeleteSelected,
  });

  const openResourceCreate = useCallback(async () => {
    try {
      await invoke("open_clipboard_create", {
        storageMode: "resource",
        groupName: resourceGroup ? getResourceFolderRoot(resourceGroup) : "",
      });
    } catch {
      showFeedback("openFailed");
    }
  }, [resourceGroup, showFeedback]);

  const confirmDialog = confirmState ? (
    <ConfirmDialog
      message={confirmState.message}
      hint={confirmState.hint}
      onConfirm={confirmState.onConfirm}
      onCancel={() => setConfirmState(null)}
    />
  ) : null;

  if (detailRecord) {
    return (
      <>
        <ResourceDetailPage
          record={detailRecord}
          typeLabel={cardTypeLabel}
          onBack={closeDetail}
          onDelete={handleDeleteRecord}
          onRecordUpdated={setDetailRecord}
          onMoveRecord={(record) => openResourceMove([record.id])}
          onTrace={handleTraceDetail}
        />
        {confirmDialog}
        {moveDialogElement}
        {moveFeedbackElement}
        {traceDialogElement}
        {cleanupDialogElement}
        {dupesDialogElement}
        {dupesNoticeElement}
      </>
    );
  }

  return (
    <div className="resource-library-page">
      {/* 回收站视图整条隐藏库工具栏（搜索/库设置/新建均与场景无关，
          回收站面板自带完整头部：返回/标题计数/选择/清空）。 */}
      {!trashOpen && (
        <LibraryToolbar
          ref={resourceSettingsButtonRef}
          search={search}
          onSearchChange={handleSearchChange}
          trashCount={trashCount}
          onToggleTrash={() => setTrashOpen(true)}
          phoneUploadButtonElement={phoneUpload.phoneUploadButtonElement}
          settingsOpen={resourceSettingsOpen}
          onToggleSettings={toggleResourceSettings}
          onCreate={() => void openResourceCreate()}
        />
      )}

      {/* 文件视图 / 工程视图切换：与工具行共用，回收站全屏时隐藏。
          文件视图的分组条上移到切换按钮同一行（children），省一行纵向空间。 */}
      {!trashOpen && (
        <ProjectViewSwitch>
          {projectView === "file" && (
            <ResourceGroupChips
              groups={resourceFolderGroups}
              selectedGroup={resourceGroup}
              onSelectGroup={handleSelectResourceGroup}
              onReorderGroups={handleReorderTopGroups}
              onManageGroups={() => {
                setResourceGroupsError(null);
                openResourceGroupManage();
              }}
            />
          )}
        </ProjectViewSwitch>
      )}

      {!trashOpen && projectView === "project" && search.trim() !== "" && (
        <ProjectSearchResults
          search={search}
          onJumped={() => {
            setSearch("");
          }}
        />
      )}

      {resourceSettingsOpen && !trashOpen && (
        <LibrarySettingsPopover
          ref={resourceSettingsPopoverRef}
          onClose={() => setResourceSettingsOpen(false)}
          libraryPath={resourceLibraryPath}
          libraryPathLoading={resourceLibraryPathLoading}
          libraryPathChanging={resourceLibraryPathChanging}
          libraryPathError={resourceLibraryPathError}
          onChangeLibraryPath={() => void handleChangeResourceLibraryPath()}
          dupesSettingsButtonElement={dupesSettingsButtonElement}
          cardSize={cardSize}
          onCardSizeChange={handleCardSizeChange}
        />
      )}

      {phoneUpload.phoneUploadPopoverElement}

      {trashOpen && <TrashPanel onBack={() => setTrashOpen(false)} />}

      {!trashOpen && projectView === "file" && (
        <>
      <ResourceFilterRow
        typeFilter={typeFilter}
        handleSelectType={handleSelectType}
        typeFilterLabel={typeFilterLabel}
        missingAllCount={missingAllCount}
        resourceTag={resourceTag}
        tagFilterOptions={tagFilterOptions}
        handleSelectTag={handleSelectTag}
        resourceGroup={resourceGroup}
        sortOrderLocal={sortOrderLocal}
        sortOptions={sortOptions}
        setSortOrderLocal={setSortOrderLocal}
      />

      {isSelecting && (
        <BatchSelectionBar
          selectedCount={selectedCount}
          totalCount={visibleIds.length}
          allSelected={allVisibleSelected}
          onToggleAll={() => void handleToggleAll()}
          onDelete={handleDeleteSelected}
          onCancel={cancelResourceSelection}
          busy={selectingAll || deletingSelected}
          busyLabel={deletingSelected ? t("common.deleting") : t("common.loading")}
          onMove={() => openResourceMove([...selectedIds])}
          onTag={() => setTagDialogIds([...selectedIds])}
        />
      )}

      {tagDialogIds && (
        <ResourceTagDialog
          ids={tagDialogIds}
          onClose={() => setTagDialogIds(null)}
          onApplied={handleBatchTagsApplied}
        />
      )}

      {/* 缺失筛选视图的操作条：重新检查（实时对账救回）与批量清理入口。 */}
      {typeFilter === "missing" && !isSelecting && (
        <MissingActionBar
          count={missingAllCount}
          recheckRunning={missingRecheckRunning}
          onRecheck={() => void runMissingRecheck()}
          onCleanup={() => void openMissingCleanup()}
        />
      )}
        </>
      )}

      {/* 分组三对话框（管理/新建改名/移动目标树）收口于 ResourceGroupDialogs。 */}
      <ResourceGroupDialogs admin={groupAdmin} resourceGroupsError={resourceGroupsError} />

      {confirmDialog}

      {projectView === "project" && !trashOpen && <ProjectView />}

      {!trashOpen && projectView === "file" && (
        <ResourceListView
          records={records}
          filteredRecords={filteredRecords}
          resourceViews={resourceViews}
          columns={columns}
          columnCount={columnCount}
          cardSize={cardSize}
          loading={loading}
          loadedOnce={loadedOnce}
          loadError={loadError}
          onRetry={() => void loadRecords(false, "resources", resourceGroup)}
          hasMore={hasMore}
          onLoadMore={() => void loadRecords(true, "resources", resourceGroup)}
          resourceGroup={resourceGroup}
          search={search}
          typeFilter={typeFilter}
          contentSort={contentSort}
          headingName={
            resourceGroup === ""
              ? t("resources.ungrouped")
              : selectedResourceFolder?.name ?? t("resources.modeResource")
          }
          isSelecting={isSelecting}
          isSelected={isSelected}
          onStartSelection={startResourceSelection}
          cardTypeLabel={cardTypeLabel}
          onOpenDetail={openDetail}
          onDelete={handleDeleteRecord}
          onToggleSelected={toggleSelected}
          onMove={handleMoveCard}
          onTrace={handleTraceCard}
          onTagClick={handleSelectTag}
          onListElement={(element) => {
            resourceListRef.current = element;
            setListElement(element);
            backToTop.containerRef(element);
          }}
          backToTop={backToTop}
          phoneUploadEmptyCardElement={phoneUpload.phoneUploadEmptyCardElement}
        />
      )}

      {feedback && (
        <div className={`resource-feedback ${feedback === "deletedWithMissing" ? "warn" : "error"}`} role="status" aria-live="polite">
          {feedback === "deleteFailed"
            ? t("resources.deleteFailed")
            : feedback === "deletedWithMissing"
              ? t("resources.deletedWithMissing", { count: missingCount })
              : t("resources.openFailed")}
        </div>
      )}
      {moveDialogElement}
      {moveFeedbackElement}
      {missingNoticeElement}
      {traceDialogElement}
      {cleanupDialogElement}
      {dupesDialogElement}
      {dupesNoticeElement}
    </div>
  );
}
